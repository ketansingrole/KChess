use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::documents::{DAMAGED_DOCUMENT, read_document, read_document_text, write_document};
use crate::host::{Host, Level};
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::{NotificationEntry, NotificationInput};

const HISTORY: &str = "notifications:history";
const VERSION: u32 = 1;
pub(crate) const MAX_ENTRIES: usize = 100;
pub(crate) const RETENTION: f64 = 30. * 24. * 60. * 60. * 1000.;
const TOO_LARGE: kchess_contracts::said::Said =
    kchess_contracts::said::TOO_MANY_NOTIFICATIONS_ARE_KEPT;

#[derive(Serialize, Deserialize)]
struct History {
    version: u32,
    entries: Vec<NotificationEntry>,
}

fn stored(host: &dyn Host, db: &Connection) -> Result<Option<Vec<NotificationEntry>>> {
    let Some(value) = read_document(host, db, HISTORY)? else {
        return Ok(read_document_text(db, HISTORY)?.is_none().then(Vec::new));
    };
    Ok(match serde_json::from_value::<History>(value) {
        Ok(history) => (history.version == VERSION).then_some(history.entries),
        Err(cause) => {
            host.log(
                Level::Warn,
                "notifications",
                &format!("The notification history is unreadable: {cause}"),
            );
            None
        }
    })
}

fn kept(mut entries: Vec<NotificationEntry>, now: f64) -> Vec<NotificationEntry> {
    entries.retain(|entry| entry.at >= now - RETENTION);
    entries.sort_by(|a, b| b.at.total_cmp(&a.at));
    entries.truncate(MAX_ENTRIES);
    entries
}

pub fn list(host: &dyn Host, db: &Connection, now: f64) -> Result<Vec<NotificationEntry>> {
    Ok(kept(stored(host, db)?.unwrap_or_default(), now))
}

fn change(
    host: &dyn Host,
    db: &Connection,
    now: f64,
    change: impl FnOnce(&mut Vec<NotificationEntry>),
) -> Result<Vec<NotificationEntry>> {
    let Some(mut entries) = stored(host, db)? else {
        return Err(CoreError::new(DAMAGED_DOCUMENT));
    };
    let before = entries.clone();
    change(&mut entries);
    let entries = kept(entries, now);
    if entries != before {
        let history = History {
            version: VERSION,
            entries: entries.clone(),
        };
        let value = serde_json::to_value(&history).map_err(|e| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_NOTIFICATIONS, e)
        })?;
        write_document(db, HISTORY, &value, &TOO_LARGE)?;
    }
    Ok(entries)
}

pub fn record(
    host: &dyn Host,
    db: &Connection,
    input: NotificationInput,
    id: String,
    now: f64,
) -> Result<Vec<NotificationEntry>> {
    let input = input.into_inner();
    change(host, db, now, |entries| {
        if let Some(key) = &input.key
            && let Some(at) = entries.iter().position(|e| e.key.as_ref() == Some(key))
        {
            if entries[at].says(&input) {
                return;
            }
            entries.remove(at);
        }
        entries.insert(
            0,
            NotificationEntry {
                id,
                at: now,
                title: input.title,
                body: input.body,
                link: input.link,
                read: input.read,
                key: input.key,
            },
        );
    })
}

pub fn mark_read(
    host: &dyn Host,
    db: &Connection,
    id: Option<&str>,
    now: f64,
) -> Result<Vec<NotificationEntry>> {
    change(host, db, now, |entries| {
        for entry in entries.iter_mut() {
            if id.is_none_or(|id| entry.id == id) {
                entry.read = true;
            }
        }
    })
}

pub fn clear(
    host: &dyn Host,
    db: &Connection,
    id: Option<&str>,
    now: f64,
) -> Result<Vec<NotificationEntry>> {
    change(host, db, now, |entries| {
        entries.retain(|entry| id.is_some_and(|id| entry.id != id))
    })
}

#[cfg(test)]
fn write_raw(db: &Connection, value: &serde_json::Value) {
    write_document(db, HISTORY, value, &TOO_LARGE).expect("written");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::in_memory;
    use kchess_contracts::types::{NotificationInputFields, NotificationLink};

    use serde_json::json;

    const NOW: f64 = 1_800_000_000_000.;

    fn input(title: &str) -> NotificationInput {
        NotificationInput::new(NotificationInputFields {
            title: title.into(),
            ..NotificationInputFields::default()
        })
        .expect("a notification")
    }

    #[test]
    fn a_history_from_a_newer_kchess_is_never_replaced() {
        in_memory(|ctx| {
            write_raw(ctx.db, &json!({ "version": 2, "entries": [] }));
            assert!(list(ctx.host, ctx.db, NOW).unwrap().is_empty());
            let refused = record(ctx.host, ctx.db, input("x"), "a".into(), NOW).unwrap_err();
            assert_eq!(refused.said, DAMAGED_DOCUMENT);
            assert!(clear(ctx.host, ctx.db, None, NOW).is_err());
        });
    }

    fn titles(entries: &[NotificationEntry]) -> Vec<&str> {
        entries.iter().map(|e| e.title.as_str()).collect()
    }

    #[test]
    fn the_same_key_replaces_or_leaves_the_one_kept() {
        in_memory(|ctx| {
            let update = |version: &str| {
                NotificationInput::new(NotificationInputFields {
                    title: format!("KChess {version} is available"),
                    link: NotificationLink::Update {
                        version: version.into(),
                    },
                    key: Some("update".into()),
                    ..NotificationInputFields::default()
                })
                .expect("a notification")
            };
            record(ctx.host, ctx.db, update("2026.12.1"), "a".into(), NOW).unwrap();
            mark_read(ctx.host, ctx.db, None, NOW).unwrap();

            let again =
                record(ctx.host, ctx.db, update("2026.12.1"), "b".into(), NOW + 1.).unwrap();
            assert_eq!(again.len(), 1);
            assert_eq!((again[0].id.as_str(), again[0].read), ("a", true));

            let newer =
                record(ctx.host, ctx.db, update("2026.12.2"), "c".into(), NOW + 2.).unwrap();
            assert_eq!(newer.len(), 1);
            assert_eq!((newer[0].id.as_str(), newer[0].read), ("c", false));
        });
    }

    #[test]
    fn read_and_cleared_one_at_a_time_or_all() {
        in_memory(|ctx| {
            for (n, title) in ["a", "b", "c"].iter().enumerate() {
                record(
                    ctx.host,
                    ctx.db,
                    input(title),
                    title.to_string(),
                    NOW + n as f64,
                )
                .unwrap();
            }
            let entries = mark_read(ctx.host, ctx.db, Some("b"), NOW).unwrap();
            let read: Vec<_> = entries.iter().map(|e| e.read).collect();
            assert_eq!(read, [false, true, false]);
            assert_eq!(
                titles(&clear(ctx.host, ctx.db, Some("c"), NOW).unwrap()),
                ["b", "a"]
            );
            assert!(
                mark_read(ctx.host, ctx.db, None, NOW)
                    .unwrap()
                    .iter()
                    .all(|e| e.read)
            );
            assert!(clear(ctx.host, ctx.db, None, NOW).unwrap().is_empty());
            assert!(list(ctx.host, ctx.db, NOW).unwrap().is_empty());
        });
    }
}
