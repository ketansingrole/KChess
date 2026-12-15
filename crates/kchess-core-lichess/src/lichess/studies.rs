use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::decode::{Loose, Object, object, present};

use super::accounts::{Lichess, Reply, path_segment};
use super::client::{Auth, Lane, TextLimit};
use super::settle::read_again;
use kchess_contracts::done_or_reconnect;
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::said::Said;
use kchess_contracts::types::{
    ChapterInput, LichessStudy, LichessStudyCopy, LichessStudyDownload, StudyExport,
    StudySyncRequest, UsageKind,
};
use kchess_domain::{js, position};

const STUDY_PGN_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 4_000_000,
    message: &kchess_contracts::said::THAT_STUDY_IS_TOO_LARGE_TO_IMPORT,
};
const MAX_CHAPTERS: usize = 64;
const MAX_STUDIES: usize = 300;

pub async fn lichess_studies(
    lichess: &Lichess,
    account: &str,
) -> CoreResult<Reply<Vec<LichessStudy>>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/by/{}", path_segment(account));
            let mut studies = lichess
                .client()
                .get(&path, &auth)
                .records("study", MAX_STUDIES, |raw: Value| study_metadata(&raw))
                .await?;
            studies.sort_by_key(|a| std::cmp::Reverse(a.updated_at));
            Ok(studies)
        })
        .await
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct StudyLine {
    id: Loose<String>,
    name: Loose<String>,
    #[serde(deserialize_with = "present")]
    created_at: Option<Loose<Whole>>,
    #[serde(deserialize_with = "present")]
    updated_at: Option<Loose<Whole>>,
}

struct Whole(i64);

impl<'de> Deserialize<'de> for Whole {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        value
            .as_i64()
            .or_else(|| {
                value
                    .as_f64()
                    .filter(|n| n.fract() == 0.0)
                    .map(|n| n as i64)
            })
            .map(Whole)
            .ok_or_else(|| serde::de::Error::custom("not a whole number"))
    }
}

fn study_metadata(raw: &Value) -> Option<LichessStudy> {
    let raw: StudyLine = object(raw)?;
    let absent_or_whole = |time: Option<Loose<Whole>>| -> Option<Option<i64>> {
        match time {
            None => Some(None),
            Some(Loose(whole)) => whole.map(|Whole(n)| Some(n)),
        }
    };
    let (Some(id), Some(name)) = (raw.id.0, raw.name.0) else {
        return None;
    };
    let valid = super::is_lichess_id(&id) && js::utf16_len(&name) <= 200;
    let (Some(created), Some(updated)) = (
        absent_or_whole(raw.created_at),
        absent_or_whole(raw.updated_at),
    ) else {
        return None;
    };
    if !valid {
        return None;
    }
    Some(LichessStudy {
        id,
        name,
        updated_at: updated.or(created).unwrap_or(0),
    })
}

use crate::store::studies::tag_value;
pub use crate::store::studies::{chapter_name, split_pgn, study_name};

pub async fn lichess_study_chapters(
    lichess: &Lichess,
    account: &str,
    id: &str,
) -> CoreResult<Reply<LichessStudyDownload>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/{}.pgn", path_segment(id));
            let query = [
                ("comments", "true".to_string()),
                ("variations", "true".to_string()),
                ("clocks", "false".to_string()),
                ("orientation", "true".to_string()),
            ];
            let (text, modified) = lichess
                .client()
                .get(&path, &auth)
                .query(&query)
                .accept("application/x-chess-pgn")
                .read_text_and_header(Some(STUDY_PGN_LIMIT), "last-modified")
                .await?;
            let chapters = split_pgn(&text)
                .into_iter()
                .take(MAX_CHAPTERS)
                .enumerate()
                .map(|(index, pgn)| ChapterInput {
                    name: chapter_name(&pgn, index),
                    pgn,
                })
                .collect();
            Ok(LichessStudyDownload {
                chapters,
                modified: modified.as_deref().and_then(http_date_ms),
            })
        })
        .await
}

const ALL_STUDIES_LIMIT: TextLimit<'static> = TextLimit {
    utf16_units: 40_000_000,
    message: &kchess_contracts::said::YOUR_STUDIES_ARE_TOO_LARGE_TO_DOWNLOAD,
};

pub async fn export_all_studies(
    lichess: &Lichess,
    account: &str,
    owner: &str,
) -> CoreResult<Reply<Vec<LichessStudyCopy>>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/by/{}/export.pgn", path_segment(owner));
            let query = [
                ("comments", "true"),
                ("variations", "true"),
                ("clocks", "false"),
                ("orientation", "true"),
            ];
            let (text, modified) = lichess
                .client()
                .get(&path, &auth)
                .query(&query)
                .accept("application/x-chess-pgn")
                .lane(Lane::Export)
                .read_text_and_header(Some(ALL_STUDIES_LIMIT), "last-modified")
                .await?;
            let modified = modified.as_deref().and_then(http_date_ms);
            Ok(group_studies(&text)
                .into_iter()
                .map(|study| LichessStudyCopy { modified, ..study })
                .collect())
        })
        .await
}

fn group_studies(text: &str) -> Vec<LichessStudyCopy> {
    let mut studies: Vec<LichessStudyCopy> = Vec::new();
    for pgn in split_pgn(text) {
        let Some((study, _)) = tag_value(&pgn, "Site").and_then(|site| study_chapter_id(&site))
        else {
            continue;
        };
        let at = match studies.iter().position(|copy| copy.id == study) {
            Some(at) => at,
            None if studies.len() < MAX_STUDIES => {
                let name = study_name(&pgn).unwrap_or_else(|| study.clone());
                studies.push(LichessStudyCopy {
                    id: study,
                    name: js::slice_utf16(&name, 100).to_string(),
                    chapters: Vec::new(),
                    modified: None,
                });
                studies.len() - 1
            }
            None => continue,
        };
        let chapters = &mut studies[at].chapters;
        if chapters.len() < MAX_CHAPTERS {
            let name = chapter_name(&pgn, chapters.len());
            chapters.push(ChapterInput { name, pgn });
        }
    }
    studies
}

pub async fn study_modified(
    lichess: &Lichess,
    account: &str,
    id: &str,
) -> CoreResult<Reply<Option<f64>>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!("/api/study/{}.pgn", path_segment(id));
            let modified = lichess
                .client()
                .request(reqwest::Method::HEAD, &path, &auth)
                .read_header("last-modified")
                .await?;
            Ok(modified.as_deref().and_then(http_date_ms))
        })
        .await
}

fn http_date_ms(text: &str) -> Option<f64> {
    let mut parts = text.split_whitespace().skip(1);
    let day: i64 = parts.next()?.parse().ok()?;
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|name| Some(*name) == parts.clone().next())? as i64
        + 1;
    parts.next();
    let year: i64 = parts.next()?.parse().ok()?;
    let mut clock = parts
        .next()?
        .split(':')
        .map(|part| part.parse::<i64>().ok());
    let (hour, minute, second) = (clock.next()??, clock.next()??, clock.next()??);
    if parts.next()? != "GMT" || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60
    {
        return None;
    }
    let days = proleptic_gregorian_days_since_1970(year, month, day);
    Some(((days * 86_400 + hour * 3_600 + minute * 60 + second) * 1_000) as f64)
}

fn proleptic_gregorian_days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let (y, m) = if month <= 2 {
        (year - 1, month + 9)
    } else {
        (year, month - 3)
    };
    let era = y.div_euclid(400);
    let of_era = y - era * 400;
    let of_year = (153 * m + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_cycle - 719_468
}

pub async fn delete_chapter(
    lichess: &Lichess,
    account: &str,
    study: &str,
    chapter: &str,
) -> CoreResult<Reply<()>> {
    lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            let path = format!(
                "/api/study/{}/{}",
                path_segment(study),
                path_segment(chapter)
            );
            lichess.client().delete(&path, &auth).send().await
        })
        .await
}

pub fn baseline_chapter(
    baseline: &str,
    study: &str,
    index: usize,
    chapters: usize,
) -> Option<(String, String)> {
    let mut games = split_pgn(baseline);
    if games.len() != chapters || index >= chapters {
        return None;
    }
    let site = tag_value(&games[index], "Site")?;
    let (of, chapter) = study_chapter_id(&site)?;
    if of != study {
        return None;
    }
    games.remove(index);
    Some((chapter, games.join("\n\n")))
}

pub async fn public_study_chapter(
    lichess: &Lichess,
    id: &str,
    chapter: &str,
) -> CoreResult<ChapterInput> {
    let path = if chapter.is_empty() {
        format!("/api/study/{}.pgn", path_segment(id))
    } else {
        format!(
            "/api/study/{}/{}.pgn",
            path_segment(id),
            path_segment(chapter)
        )
    };
    let query = [
        ("comments", "true".to_string()),
        ("variations", "true".to_string()),
        ("clocks", "false".to_string()),
        ("orientation", "true".to_string()),
    ];
    let text = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Study))
        .query(&query)
        .accept("application/x-chess-pgn")
        .read_text(Some(STUDY_PGN_LIMIT))
        .await?;
    let pgn = split_pgn(&text)
        .into_iter()
        .next()
        .ok_or_else(|| CoreError::new(kchess_contracts::said::THAT_STUDY_HAS_NO_CHAPTER_TO_OPEN))?;
    Ok(ChapterInput {
        name: chapter_name(&pgn, 0),
        pgn,
    })
}

pub async fn export_to_lichess_study(
    lichess: &Lichess,
    account: &str,
    study_id: &str,
    name: &str,
    pgn: &str,
) -> CoreResult<Reply<StudyExport>> {
    let exported = lichess
        .as_account(account, UsageKind::Study, |auth| async move {
            if !study_id.is_empty() {
                import_pgn(lichess, &auth, study_id, name, pgn).await?;
                return Ok(Exported::Filled(study_id.to_string()));
            }
            let created: Object<CreatedStudy> = lichess
                .client()
                .post("/api/study", &auth)
                .form(&[
                    ("name", name),
                    ("visibility", "private"),
                    ("computer", "everyone"),
                    ("explorer", "everyone"),
                    ("cloneable", "owner"),
                    ("shareable", "owner"),
                    ("chat", "member"),
                ])
                .read_json()
                .await?;
            let id = created
                .0
                .and_then(|created| created.id.0)
                .filter(|id| !id.is_empty())
                .ok_or_else(|| {
                    CoreError::new(kchess_contracts::said::LICHESS_DID_NOT_CREATE_THE_STUDY)
                })?;
            Ok(match import_pgn(lichess, &auth, &id, name, pgn).await {
                Ok(()) => Exported::Filled(id),
                Err(cause) => Exported::Unfilled(id, cause),
            })
        })
        .await?;
    Ok(match exported {
        Reply::NeedsReconnect => Reply::NeedsReconnect,
        Reply::Done(Exported::Filled(id)) => Reply::Done(StudyExport {
            id,
            unfinished: None,
        }),
        Reply::Done(Exported::Unfilled(id, cause)) => {
            let unfinished = settle_created(lichess, account, &id, pgn, cause).await;
            Reply::Done(StudyExport { id, unfinished })
        }
    })
}

enum Exported {
    Filled(String),
    Unfilled(String, CoreError),
}

async fn import_pgn(
    lichess: &Lichess,
    auth: &Auth,
    id: &str,
    name: &str,
    pgn: &str,
) -> CoreResult<()> {
    let path = format!("/api/study/{}/import-pgn", path_segment(id));
    let imported: Object<Imported> = lichess
        .client()
        .post(&path, auth)
        .form(&[("pgn", pgn), ("name", name)])
        .read_json()
        .await?;
    imported_all(&imported, split_pgn(pgn).len().max(1))
}

async fn settle_created(
    lichess: &Lichess,
    account: &str,
    id: &str,
    pgn: &str,
    cause: CoreError,
) -> Option<Said> {
    let held = read_again(|| lichess_study_chapters(lichess, account, id)).await;
    let (Ok(Reply::Done(held)), Ok(sent)) = (held, valid_chapters(pgn)) else {
        return Some(cause.said);
    };
    let landed = landed(&held_chapters(held.chapters), &sent).unwrap_or(0);
    (landed < sent.len()).then(|| {
        kchess_contracts::said::lichess_holds_only_of_chapters_upload_again(
            landed.to_string(),
            sent.len().to_string(),
        )
    })
}

fn held_chapters(chapters: Vec<ChapterInput>) -> Vec<Chapter> {
    let joined: Vec<String> = chapters.into_iter().map(|chapter| chapter.pgn).collect();
    valid_chapters(&joined.join("\n\n")).unwrap_or_default()
}

fn landed(remote: &[Chapter], sent: &[Chapter]) -> CoreResult<usize> {
    let ours = remote.len() <= sent.len()
        && remote
            .iter()
            .zip(sent)
            .all(|(remote, sent)| movetext(&remote.pgn) == movetext(&sent.pgn));
    match remote {
        _ if ours => Ok(remote.len()),
        [only] if matches!(movetext(&only.pgn), "" | "*") => Ok(0),
        _ => Err(CoreError::new(
            kchess_contracts::said::THE_CLOUD_STUDY_CHANGED_DOWNLOAD_ITS_LATEST,
        )),
    }
}

async fn fill_made_study(
    lichess: &Lichess,
    request: &StudySyncRequest,
) -> CoreResult<Reply<Vec<ChapterInput>>> {
    let after = valid_chapters(&request.pgn)?;
    let current = done_or_reconnect!(
        lichess_study_chapters(lichess, &request.account, &request.study_id).await?
    )
    .chapters;
    let held = landed(&held_chapters(current), &after)?;
    if let Some(first) = after.get(held) {
        let name = map_get(&first.headers, "ChapterName")
            .or_else(|| map_get(&first.headers, "Event"))
            .unwrap_or("New chapter")
            .to_string();
        let rest: Vec<&str> = after[held..].iter().map(|game| game.pgn.as_str()).collect();
        let rest = rest.join("\n\n");
        done_or_reconnect!(
            lichess
                .as_account(&request.account, UsageKind::Study, |auth| async move {
                    import_pgn(lichess, &auth, &request.study_id, &name, &rest).await
                })
                .await?
        );
    }
    let chapters = done_or_reconnect!(
        lichess_study_chapters(lichess, &request.account, &request.study_id).await?
    )
    .chapters;
    if chapters.len() < after.len() {
        return Err(CoreError::new(
            kchess_contracts::said::lichess_holds_only_of_chapters_upload_again(
                chapters.len().to_string(),
                after.len().to_string(),
            ),
        ));
    }
    Ok(Reply::Done(chapters))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct CreatedStudy {
    id: Loose<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Imported {
    chapters: Loose<Vec<IgnoredAny>>,
}

fn imported_all(imported: &Object<Imported>, games: usize) -> CoreResult<()> {
    let added = imported
        .0
        .as_ref()
        .and_then(|imported| imported.chapters.0.as_ref())
        .map_or(0, Vec::len);
    if added == 0 {
        return Err(CoreError::new(
            kchess_contracts::said::lichess_added_no_chapters_a_study_holds(
                MAX_CHAPTERS.to_string(),
            ),
        ));
    }
    if added < games {
        return Err(CoreError::new(
            kchess_contracts::said::lichess_added_only_of_chapters_a_study(
                added.to_string(),
                games.to_string(),
                MAX_CHAPTERS.to_string(),
            ),
        ));
    }
    Ok(())
}

fn upload_turn(study: &str) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    static TURNS: crate::tasks::KeyedLocks<String> = crate::tasks::KeyedLocks::new();
    TURNS.of(study.to_string())
}

fn pending_chapters(
    remote: &[Chapter],
    before: &[Chapter],
    after: &[Chapter],
) -> CoreResult<Vec<Pending>> {
    let mut pending = vec![Pending::MovesAndTags; before.len()];
    let mut changed_remotely = remote.len() < before.len() || remote.len() > after.len();
    if !changed_remotely {
        for (index, game) in remote.iter().enumerate() {
            match before.get(index) {
                Some(expected) if game.pgn == expected.pgn => {}
                Some(expected) => match interrupted(game, expected, &after[index]) {
                    Some(left) => pending[index] = left,
                    None => changed_remotely = true,
                },
                None if uploaded(game, &after[index], &[]) => {}
                _ => changed_remotely = true,
            }
        }
    }
    if changed_remotely {
        return Err(CoreError::new(
            kchess_contracts::said::THE_CLOUD_STUDY_CHANGED_DOWNLOAD_ITS_LATEST,
        ));
    }
    Ok(pending)
}

fn chapter_ids(chapters: &[Chapter], study_id: &str) -> CoreResult<Vec<String>> {
    let mut ids = Vec::with_capacity(chapters.len());
    for game in chapters {
        let site = map_get(&game.headers, "Site").unwrap_or("");
        match study_chapter_id(site) {
            Some((study, chapter)) if study == study_id => ids.push(chapter),
            _ => {
                return Err(CoreError::new(
                    kchess_contracts::said::MISSING_CLOUD_CHAPTER_IDENTITY_DOWNLOAD_THE_STUDY,
                ));
            }
        }
    }
    Ok(ids)
}

fn tags_pgn(game: &Chapter, expected: &Chapter) -> String {
    let mut tags = game.headers.clone();
    let site = map_get(&expected.headers, "Site").unwrap_or("").to_string();
    map_set(&mut tags, "Site", &site);
    for (key, _) in &expected.headers {
        if map_get(&tags, key).is_none() {
            map_set(&mut tags, key, "");
        }
    }
    tags.iter()
        .map(|(key, value)| {
            let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
            format!("[{key} \"{escaped}\"]")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub async fn sync_lichess_study(
    lichess: &Lichess,
    request: &StudySyncRequest,
) -> CoreResult<Reply<Vec<ChapterInput>>> {
    let turn = upload_turn(&request.study_id);
    let _turn = turn.lock().await;
    if request.baseline.trim().is_empty() {
        return fill_made_study(lichess, request).await;
    }
    let before = valid_chapters(&request.baseline)?;
    let after = valid_chapters(&request.pgn)?;
    let wanted = after.len();
    if before.is_empty() || before.len() > after.len() || before.len() > MAX_CHAPTERS {
        return Err(CoreError::new(
            kchess_contracts::said::CHAPTER_STRUCTURE_CHANGED_UPLOAD_A_NEW_CLOUD,
        ));
    }
    let current = done_or_reconnect!(
        lichess_study_chapters(lichess, &request.account, &request.study_id).await?
    )
    .chapters;
    let joined: Vec<String> = current.iter().map(|chapter| chapter.pgn.clone()).collect();
    let remote = valid_chapters(&joined.join("\n\n"))?;
    let pending = pending_chapters(&remote, &before, &after)?;
    let appended = remote.len().saturating_sub(before.len());
    let ids = chapter_ids(&before, &request.study_id)?;
    let result = lichess
        .as_account(&request.account, UsageKind::Study, |auth| async move {
            for (index, expected) in before.iter().enumerate() {
                let game = &after[index];
                if game.pgn == expected.pgn || pending[index] == Pending::Nothing {
                    continue;
                }
                let base = format!(
                    "/api/study/{}/{}",
                    path_segment(&request.study_id),
                    path_segment(&ids[index])
                );
                if pending[index] == Pending::MovesAndTags {
                    let _: Value = lichess
                        .client()
                        .post(&format!("{base}/moves"), &auth)
                        .form(&[("pgn", game.pgn.as_str())])
                        .read_json()
                        .await?;
                }
                let tags_pgn = tags_pgn(game, expected);
                let _: Value = lichess
                    .client()
                    .post(&format!("{base}/tags"), &auth)
                    .form(&[("pgn", tags_pgn.as_str())])
                    .read_json()
                    .await?;
            }
            for game in after.iter().skip(before.len() + appended) {
                let name = map_get(&game.headers, "ChapterName")
                    .or_else(|| map_get(&game.headers, "Event"))
                    .unwrap_or("New chapter")
                    .to_string();
                let path = format!("/api/study/{}/import-pgn", path_segment(&request.study_id));
                let imported: Object<Imported> = lichess
                    .client()
                    .post(&path, &auth)
                    .form(&[("pgn", game.pgn.as_str()), ("name", name.as_str())])
                    .read_json()
                    .await?;
                imported_all(&imported, 1)?;
            }
            Ok(())
        })
        .await?;
    done_or_reconnect!(result);
    let chapters = done_or_reconnect!(
        lichess_study_chapters(lichess, &request.account, &request.study_id).await?
    )
    .chapters;
    if chapters.len() < wanted {
        return Err(CoreError::new(
            kchess_contracts::said::lichess_holds_only_of_chapters_upload_again(
                chapters.len().to_string(),
                wanted.to_string(),
            ),
        ));
    }
    Ok(Reply::Done(chapters))
}

fn movetext(pgn: &str) -> &str {
    let mut rest = pgn.trim_start();
    while rest.starts_with('[') {
        rest = rest
            .split_once('\n')
            .map_or("", |(_, tail)| tail)
            .trim_start();
    }
    rest.trim_end()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Pending {
    MovesAndTags,
    Tags,
    Nothing,
}

fn has_tags(remote: &Chapter, chapter: &Chapter, removed: &[&str]) -> bool {
    chapter
        .headers
        .iter()
        .filter(|(key, _)| key != "Site")
        .all(|(key, value)| map_get(&remote.headers, key) == Some(value.as_str()))
        && removed
            .iter()
            .all(|key| map_get(&remote.headers, key).is_none_or(str::is_empty))
}

fn uploaded(remote: &Chapter, chapter: &Chapter, removed: &[&str]) -> bool {
    movetext(&remote.pgn) == movetext(&chapter.pgn) && has_tags(remote, chapter, removed)
}

fn interrupted(remote: &Chapter, baseline: &Chapter, edit: &Chapter) -> Option<Pending> {
    let removed: Vec<&str> = baseline
        .headers
        .iter()
        .map(|(key, _)| key.as_str())
        .filter(|key| *key != "Site" && map_get(&edit.headers, key).is_none())
        .collect();
    if uploaded(remote, edit, &removed) {
        Some(Pending::Nothing)
    } else if movetext(&remote.pgn) == movetext(&edit.pgn) && has_tags(remote, baseline, &[]) {
        Some(Pending::Tags)
    } else {
        None
    }
}

fn study_chapter_id(site: &str) -> Option<(String, String)> {
    let mut from = 0;
    while let Some(at) = site[from..].find("/study/") {
        let start = from + at + "/study/".len();
        from = start;
        let Some(study) = site.get(start..start + 8) else {
            continue;
        };
        let Some(rest) = site.get(start + 8..).and_then(|r| r.strip_prefix('/')) else {
            continue;
        };
        let Some(chapter) = rest.get(..8) else {
            continue;
        };
        let tail = &rest[8..];
        let tail_ok = tail.is_empty() || tail.starts_with('?') || tail.starts_with('#');
        let ids_ok = super::is_lichess_id(study) && super::is_lichess_id(chapter);
        if ids_ok && tail_ok {
            return Some((study.to_string(), chapter.to_string()));
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
struct Chapter {
    headers: Vec<(String, String)>,
    pgn: String,
}

fn valid_chapters(pgn: &str) -> CoreResult<Vec<Chapter>> {
    let games = position::pgn_games(pgn);
    if games.is_empty() || games.len() > MAX_CHAPTERS {
        return Err(CoreError::new(
            kchess_contracts::said::USE_UP_TO_64_VALID_CHAPTERS,
        ));
    }
    let mut chapters = Vec::with_capacity(games.len());
    for game in games {
        match game.problem {
            Some("start") => {
                return Err(CoreError::new(
                    kchess_contracts::said::INVALID_CHAPTER_STARTING_POSITION,
                ));
            }
            Some("move") => {
                return Err(CoreError::new(
                    kchess_contracts::said::THE_CHAPTER_CONTAINS_AN_ILLEGAL_MOVE,
                ));
            }
            _ => {}
        }
        let mut headers = Vec::new();
        for (key, value) in &game.headers {
            map_set(&mut headers, key, value);
        }
        chapters.push(Chapter {
            headers,
            pgn: game.pgn,
        });
    }
    Ok(chapters)
}

fn map_get<'a>(map: &'a [(String, String)], key: &str) -> Option<&'a str> {
    map.iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn map_set(map: &mut Vec<(String, String)>, key: &str, value: &str) {
    match map.iter_mut().find(|(name, _)| name == key) {
        Some(entry) => entry.1 = value.to_string(),
        None => map.push((key.to_string(), value.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_of_every_study_is_grouped_by_study() {
        let text = [
            "[StudyName \"Openings\"]\n[ChapterName \"Italian\"]\n[Site \"https://lichess.org/study/aaaaaaaa/cccccc01\"]\n\n1. e4 *",
            "[StudyName \"Endgames\"]\n[ChapterName \"Lucena\"]\n[Site \"https://lichess.org/study/bbbbbbbb/cccccc02\"]\n\n*",
            "[StudyName \"Openings\"]\n[ChapterName \"Ruy\"]\n[Site \"https://lichess.org/study/aaaaaaaa/cccccc03\"]\n\n1. e4 e5 *",
            "[Event \"Not a study\"]\n[Site \"https://lichess.org/abcdefgh\"]\n\n*",
        ]
        .join("\n\n\n");
        let studies = group_studies(&text);
        let shape: Vec<(&str, &str, Vec<&str>)> = studies
            .iter()
            .map(|study| {
                let names = study.chapters.iter().map(|c| c.name.as_str()).collect();
                (study.id.as_str(), study.name.as_str(), names)
            })
            .collect();
        assert_eq!(
            shape,
            [
                ("aaaaaaaa", "Openings", vec!["Italian", "Ruy"]),
                ("bbbbbbbb", "Endgames", vec!["Lucena"]),
            ]
        );
    }

    #[test]
    fn a_linked_chapter_is_found_in_the_baseline() {
        let chapter =
            |id: &str| format!("[Site \"https://lichess.org/study/aaaaaaaa/{id}\"]\n\n1. e4 *");
        let baseline = [
            chapter("cccccc01"),
            chapter("cccccc02"),
            chapter("cccccc03"),
        ]
        .join("\n\n");
        assert_eq!(
            baseline_chapter(&baseline, "aaaaaaaa", 1, 3),
            Some((
                "cccccc02".to_string(),
                [chapter("cccccc01"), chapter("cccccc03")].join("\n\n")
            ))
        );
        assert_eq!(baseline_chapter(&baseline, "aaaaaaaa", 1, 4), None);
        assert_eq!(baseline_chapter(&baseline, "bbbbbbbb", 1, 3), None);
        assert_eq!(baseline_chapter(&baseline, "aaaaaaaa", 3, 3), None);
    }

    #[test]
    fn a_comment_or_tag_value_never_starts_a_chapter() {
        let pgn = "[Event \"Test {Open\"]\n\n1. e4 { A plan:\n\n[Event \"inner\"] } e5 *";
        let text = format!(
            "{pgn}\n\n{pgn}\n\n[Event \"Third\"]\n\n1. d4 ; note {{\n\n[Event \"Fourth\"]\n\n1. c4 *"
        );
        let games = split_pgn(&text);
        assert_eq!(games.len(), 4, "{games:#?}");
        assert!(games[0].ends_with("e5 *"), "{}", games[0]);
        assert!(games[2].ends_with("; note {"), "{}", games[2]);
    }

    #[test]
    fn a_backslash_escapes_only_inside_a_tag_value() {
        let next = "\n\n[Event \"Next\"]\n\n1. d4 *";
        let escaped_quote = format!("[Event \"x\\\" {{\"]\n\n1. e4 *{next}");
        let brace_in_value = format!("[Event \"a {{\"]\n\n1. e4 *{next}");
        let backslash_in_comment = format!("[Event \"c\"]\n\n1. e4 {{ a\\}} e5 *{next}");
        for text in [escaped_quote, brace_in_value, backslash_in_comment] {
            let games = split_pgn(&text);
            assert_eq!(games.len(), 2, "{text}: {games:#?}");
            assert!(games[0].ends_with('*'), "{}", games[0]);
            assert_eq!(games[1], "[Event \"Next\"]\n\n1. d4 *");
        }
    }
}

#[cfg(test)]
mod tag_tests {
    use super::{chapter_name, study_name};

    #[test]
    fn titles_with_quotes_are_read_whole() {
        let pgn = "[Event \"Open \\\"A\\\"\"]\n[StudyName \"My \\\"Best\\\" Lines\"]\n\
                   [ChapterName \"The \\\"Najdorf\\\"\"]\n\n1. e4 c5 *";
        assert_eq!(study_name(pgn).as_deref(), Some("My \"Best\" Lines"));
        assert_eq!(chapter_name(pgn, 0), "The \"Najdorf\"");
        let unnamed = "[Event \"Open \\\"A\\\"\"]\n\n1. e4 *";
        assert_eq!(chapter_name(unnamed, 0), "Open \"A\"");
        assert_eq!(chapter_name("1. e4 *", 2), "Chapter 3");
    }
}
