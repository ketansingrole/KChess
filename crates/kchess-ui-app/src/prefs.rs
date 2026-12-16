use kchess_contracts::calls;
use kchess_ui::text;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex};

use gpui_kit::{App, Context, Global};
use kchess_contracts::Level;
use kchess_contracts::types::ProfileArea;
pub use kchess_contracts::types::{ViewPreference, ViewPreferences};

use crate::core::AppCore;
use crate::quit::{BoxedSave, Saved};
use crate::writer::{Store, Writer};

#[derive(Default)]
pub struct Preferences {
    values: ViewPreferences,
    failed: Failed,
    writes: Option<Writer<ViewPreference>>,
    sending: Sending,
    changes: u64,
    changed_at: HashMap<&'static str, u64>,
    reads: u64,
    used: bool,
}

type Failed = Arc<Mutex<HashMap<&'static str, (ViewPreference, String)>>>;
type Sending = Arc<Mutex<HashMap<&'static str, usize>>>;

impl Global for Preferences {}

impl Preferences {
    fn read(values: ViewPreferences) -> Preferences {
        Preferences {
            used: values.any_kept,
            values,
            ..Preferences::default()
        }
    }

    fn unsaved(&self, key: &str) -> bool {
        self.failed
            .lock()
            .is_ok_and(|failed| failed.contains_key(key))
    }

    fn write(&mut self, change: ViewPreference) {
        let key = change.key();
        self.changes += 1;
        self.changed_at.insert(key, self.changes);
        if let Some(writes) = &self.writes
            && writes.send(change)
            && let Ok(mut sending) = self.sending.lock()
        {
            *sending.entry(key).or_default() += 1;
        }
    }

    fn adopt(&mut self, saved: ViewPreferences, since: u64) -> bool {
        let mut changed = false;
        for kept in saved.each() {
            let key = kept.key();
            let sending = self
                .sending
                .lock()
                .is_ok_and(|sending| sending.contains_key(key));
            if sending
                || self.unsaved(key)
                || self.changed_at.get(key).is_some_and(|at| *at > since)
                || kept.current(&self.values) == kept
            {
                continue;
            }
            kept.apply(&mut self.values);
            changed = true;
        }
        changed
    }

    fn flushed(&self) -> BoxedSave {
        match &self.writes {
            Some(writes) => writes.flushed(),
            None => Box::pin(async { Ok(()) }),
        }
    }
}

struct Saving<F> {
    failed: Failed,
    sending: Sending,
    save: F,
}

impl<F> Saving<F> {
    fn record(&self, change: ViewPreference, result: Result<(), String>) {
        if let Ok(mut failed) = self.failed.lock() {
            match result {
                Ok(()) => failed.remove(change.key()),
                Err(cause) => failed.insert(change.key(), (change, cause)),
            };
        }
    }
}

impl<F, Fut> Store for Saving<F>
where
    F: Fn(ViewPreference) -> Fut + Send + 'static,
    Fut: Future<Output = Result<(), String>> + Send + 'static,
{
    type Write = ViewPreference;

    async fn write(&mut self, change: ViewPreference) {
        let result = (self.save)(change.clone()).await;
        if let Ok(mut sending) = self.sending.lock()
            && let Some(count) = sending.get_mut(change.key())
        {
            *count -= 1;
            if *count == 0 {
                sending.remove(change.key());
            }
        }
        self.record(change, result);
    }

    async fn flush(&mut self, retry: bool) -> Saved {
        let again: Vec<ViewPreference> = match self.failed.lock() {
            Ok(failed) if retry => failed.values().map(|(change, _)| change.clone()).collect(),
            _ => Vec::new(),
        };
        for change in again {
            let result = (self.save)(change.clone()).await;
            self.record(change, result);
        }
        let cause = self
            .failed
            .lock()
            .ok()
            .and_then(|failed| failed.values().next().map(|(_, cause)| cause.clone()));
        match cause {
            Some(cause) => Err(text::services::a_view_preference_could_not_be(&cause)),
            None => Ok(()),
        }
    }
}

#[cfg(any(test, feature = "test-support"))]
pub fn init(cx: &mut App) {
    let values = cx
        .global::<AppCore>()
        .bridge
        .request_now(calls::ViewPreferences {});
    start(values, cx);
}

pub fn start(values: Result<ViewPreferences, kchess_contracts::CoreError>, cx: &mut App) {
    let values = match values {
        Ok(values) => values,
        Err(cause) => {
            crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("Loading saved view preferences failed: {}", cause.message),
            );
            ViewPreferences::default()
        }
    };
    let mut prefs = Preferences::read(values);
    let core = Arc::clone(&cx.global::<AppCore>().bridge);
    let saving = Saving {
        failed: Arc::clone(&prefs.failed),
        sending: Arc::clone(&prefs.sending),
        save: move |change: ViewPreference| {
            let key = change.key();
            let save = core.request(calls::SetViewPreference { preference: change });
            async move {
                save.await.map(|_| ()).map_err(|cause| {
                    crate::log::write(
                        Level::Warn,
                        "view-preferences",
                        &format!("Saving a view preference failed: {key} {}", cause.message),
                    );
                    cause.message
                })
            }
        },
    };
    prefs.writes = Some(Writer::start(
        saving,
        text::services::VIEW_PREFERENCES_ARE_CLOSED.as_str(),
        cx,
    ));
    cx.set_global(prefs);
    crate::quit::on_quit(cx, |cx| {
        cx.try_global::<Preferences>().map(Preferences::flushed)
    });
    crate::core::on_profile_change(cx, &[ProfileArea::ViewPreferences], reload);
}

fn reload(cx: &mut App) {
    let prefs = cx.default_global::<Preferences>();
    prefs.reads += 1;
    let (read, since) = (prefs.reads, prefs.changes);
    let saved = cx.global::<AppCore>().request(calls::ViewPreferences {});
    cx.spawn(async move |cx| {
        let saved = match saved.await {
            Ok(saved) => saved,
            Err(cause) => {
                return crate::log::write(
                    Level::Warn,
                    "view-preferences",
                    &format!("Reading view preferences failed: {}", cause.message),
                );
            }
        };
        cx.update(|cx| {
            let prefs = cx.default_global::<Preferences>();
            if prefs.reads == read {
                prefs.adopt(saved, since);
            }
        });
    })
    .detach();
}

pub fn get(cx: &App) -> &ViewPreferences {
    static NONE: LazyLock<ViewPreferences> = LazyLock::new(ViewPreferences::default);
    cx.try_global::<Preferences>()
        .map_or(&*NONE, |prefs| &prefs.values)
}

pub fn used(cx: &App) -> bool {
    cx.try_global::<Preferences>()
        .is_some_and(|prefs| prefs.used)
}

pub fn set(cx: &mut App, change: ViewPreference) {
    let prefs = cx.default_global::<Preferences>();
    if change.current(&prefs.values) == change && !prefs.unsaved(change.key()) {
        return;
    }
    change.clone().apply(&mut prefs.values);
    prefs.write(change);
}

pub fn observe<V: 'static, K: PartialEq + 'static>(
    cx: &mut Context<V>,
    read: impl Fn(&ViewPreferences) -> K + 'static,
) {
    let mut shown = read(get(cx));
    cx.observe_global::<Preferences>(move |_, cx| {
        let now = read(get(cx));
        if now != shown {
            shown = now;
            cx.notify();
        }
    })
    .detach();
}

#[track_caller]
pub fn take_file(cx: &mut App, file: &Path, read: impl FnOnce(&str) -> Option<ViewPreference>) {
    crate::slow_calls::call("an earlier release's profile file (prefs::take_file)");
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(cause) if cause.kind() == std::io::ErrorKind::NotFound => return,
        Err(cause) => {
            crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("{} unreadable: {cause}", file.display()),
            );
            return;
        }
    };
    if let Some(change) = read(&text) {
        set(cx, change);
    }
    let kept = cx.try_global::<Preferences>().map(Preferences::flushed);
    let file = file.to_path_buf();
    cx.spawn(async move |cx| {
        if let Some(kept) = kept
            && let Err(cause) = kept.await
        {
            return crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("{} kept: its value was not saved: {cause}", file.display()),
            );
        }
        let removed = gpui_kit::AppContext::background_spawn(&*cx, {
            let file = file.clone();
            async move { std::fs::remove_file(file) }
        })
        .await;
        if let Err(cause) = removed {
            crate::log::write(
                Level::Warn,
                "view-preferences",
                &format!("{} not removed: {cause}", file.display()),
            );
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use ViewPreference::{AnalysisLines, BookPage, PuzzleMode, StudiesTab, WatchTab};
    use futures::executor::LocalPool;
    use futures::task::LocalSpawnExt as _;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn refused_writes_are_retried_at_quit_until_the_profile_keeps_them() {
        let refuse = Arc::new(AtomicBool::new(true));
        let stored = Arc::new(Mutex::new(Vec::<ViewPreference>::new()));
        let failed = Failed::default();
        let (writes, queue) = Writer::queued("closed");
        let mut pool = LocalPool::new();
        let saving = Saving {
            failed: Arc::clone(&failed),
            sending: Sending::default(),
            save: {
                let refuse = Arc::clone(&refuse);
                let stored = Arc::clone(&stored);
                move |change| {
                    let result = if refuse.load(Ordering::SeqCst) {
                        Err("disk full".to_string())
                    } else {
                        stored.lock().unwrap().push(change);
                        Ok(())
                    };
                    async move { result }
                }
            },
        };
        pool.spawner()
            .spawn_local(crate::writer::write_in_order(saving, queue))
            .unwrap();
        let mut prefs = Preferences {
            failed: Arc::clone(&failed),
            writes: Some(writes),
            ..Preferences::default()
        };
        prefs.write(WatchTab(Some(kchess_contracts::types::WatchTab::Tv)));
        prefs.write(PuzzleMode(None));
        prefs.write(BookPage(Some(1)));
        pool.run_until_stalled();
        assert!(prefs.unsaved("kchess:watch-tab") && prefs.unsaved("kchess:puzzle-mode"));
        let quit = pool.run_until(prefs.flushed());
        assert!(quit.unwrap_err().contains("disk full"));

        refuse.store(false, Ordering::SeqCst);
        prefs.write(BookPage(Some(2)));
        pool.run_until_stalled();
        assert!(!prefs.unsaved("kchess:book-page"));
        assert_eq!(pool.run_until(prefs.flushed()), Ok(()));
        let mut kept = stored.lock().unwrap().clone();
        kept.sort_by_key(ViewPreference::key);
        assert_eq!(
            kept,
            [
                BookPage(Some(2)),
                PuzzleMode(None),
                WatchTab(Some(kchess_contracts::types::WatchTab::Tv)),
            ]
        );
        assert!(failed.lock().unwrap().is_empty());
        prefs.writes = None;
    }

    #[test]
    fn takes_another_apps_preferences_but_keeps_newer_local_changes() {
        let (writes, _queue) = Writer::queued("closed");
        let mut prefs = Preferences {
            writes: Some(writes),
            ..Preferences::default()
        };
        prefs.values.watch_tab = Some(kchess_contracts::types::WatchTab::Tv);
        prefs.values.book_page = Some(1);
        let since = prefs.changes;
        prefs.values.studies_tab = Some(kchess_contracts::types::StudiesTab::Device);
        prefs.write(StudiesTab(Some(
            kchess_contracts::types::StudiesTab::Device,
        )));
        let saved = ViewPreferences {
            watch_tab: Some(kchess_contracts::types::WatchTab::Broadcasts),
            studies_tab: Some(kchess_contracts::types::StudiesTab::Lichess),
            chat_open: Some(true),
            ..ViewPreferences::default()
        };
        assert!(prefs.adopt(saved.clone(), since));
        assert_eq!(
            prefs.values.watch_tab,
            Some(kchess_contracts::types::WatchTab::Broadcasts)
        );
        assert_eq!(prefs.values.chat_open, Some(true));
        assert_eq!(
            prefs.values.studies_tab,
            Some(kchess_contracts::types::StudiesTab::Device)
        );
        assert_eq!(prefs.values.book_page, None);
        assert!(!prefs.adopt(saved, prefs.changes));
        assert_eq!(
            prefs.values.studies_tab,
            Some(kchess_contracts::types::StudiesTab::Device)
        );
        prefs.writes = None;
    }

    #[gpui_kit::test]
    fn an_earlier_releases_file_becomes_the_preference_once(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("old.json");
        let read = |text: &str| Some(AnalysisLines(Some(text.parse().ok()?)));
        cx.update(|cx| {
            cx.set_global(Preferences::default());
            set(cx, AnalysisLines(Some(1)));
            take_file(cx, &file, read);
            assert_eq!(get(cx).analysis_lines, Some(1), "no file changes nothing");

            std::fs::write(&file, "2").expect("the file");
            take_file(cx, &file, read);
            assert_eq!(get(cx).analysis_lines, Some(2));
        });
        cx.run_until_parked();
        assert!(!file.exists());
        cx.update(|cx| {
            std::fs::write(&file, "damaged").expect("the file");
            take_file(cx, &file, read);
            assert_eq!(get(cx).analysis_lines, Some(2));
        });
        cx.run_until_parked();
        assert!(!file.exists());
    }

    struct Reader;

    #[gpui_kit::test]
    fn a_change_notifies_the_views_that_read_it(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        cx.update(|cx| cx.set_global(Preferences::default()));
        let reader = cx.new(|cx| {
            observe(cx, |prefs| prefs.watch_tab);
            Reader
        });
        let notified = std::rc::Rc::new(std::cell::Cell::new(0));
        cx.update(|cx| {
            let notified = std::rc::Rc::clone(&notified);
            cx.observe(&reader, move |_, _| notified.set(notified.get() + 1))
                .detach();
        });
        cx.update(|cx| set(cx, BookPage(Some(3))));
        cx.run_until_parked();
        assert_eq!(notified.get(), 0, "another preference changed");

        cx.update(|cx| set(cx, WatchTab(Some(kchess_contracts::types::WatchTab::Tv))));
        cx.run_until_parked();
        assert_eq!(notified.get(), 1);

        let saved = ViewPreferences {
            watch_tab: Some(kchess_contracts::types::WatchTab::Broadcasts),
            ..ViewPreferences::default()
        };
        cx.update(|cx| {
            let prefs = cx.default_global::<Preferences>();
            let since = prefs.changes;
            prefs.adopt(saved, since)
        });
        cx.run_until_parked();
        assert_eq!(notified.get(), 2, "another app's change");
    }

    #[gpui_kit::test]
    fn an_earlier_releases_file_stays_until_its_value_is_saved(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().expect("a folder");
        let file = dir.path().join("old.json");
        std::fs::write(&file, "2").expect("the file");
        let failed = Failed::default();
        let (writes, queue) = Writer::queued("closed");
        let saving = Saving {
            failed: Arc::clone(&failed),
            sending: Sending::default(),
            save: |_change| async { Err::<(), _>("disk full".to_string()) },
        };
        cx.foreground_executor()
            .spawn(crate::writer::write_in_order(saving, queue))
            .detach();
        cx.update(|cx| {
            cx.set_global(Preferences {
                failed,
                writes: Some(writes),
                ..Preferences::default()
            });
            take_file(cx, &file, |text| {
                Some(AnalysisLines(Some(text.parse().ok()?)))
            });
        });
        cx.run_until_parked();
        assert!(file.exists(), "kept for the next start");
    }
}
