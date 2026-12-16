use crate::log::ResultExt as _;
use kchess_ui::text;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::core::{Answer, AppCore, ClientEvent, CoreBridge, CoreEvent, Reads};
use crate::quit::{BoxedSave, Saved};
use crate::writer::{Store, Writer};
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::{App, AppContext as _, Entity, EventEmitter, Global, WeakEntity};
use kchess_contracts::calls::{self, CustomThemes, DesktopSettings, SaveDesktopSettings};
pub use kchess_contracts::setting_key::SettingKey;
use kchess_contracts::types::{AppTheme, CustomThemeReport, Settings, SettingsFields};
use kchess_contracts::{CoreError, Level};

const SAVE_DELAY: Duration = Duration::from_millis(400);

const EDIT_WINDOW: Duration = Duration::from_secs(5);

pub struct AppSettings {
    pub settings: SettingsFields,
    stored: SettingsFields,
    pub custom_themes: Vec<AppTheme>,
    pub themes_dir: String,
    pub theme_problems: Vec<kchess_contracts::said::Said>,
    dirty: bool,
    pending: usize,
    queued: SettingsFields,
    failed: bool,
    save_soon: crate::timer::Debounce,
    writes: Writer<Save>,
    reads: Reads,
    last_edit: Option<Edit>,
    edits: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub id: u64,
    pub changes: Vec<Change>,
    at: Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub key: SettingKey,
    pub before: SettingsFields,
    pub after: SettingsFields,
}

impl Change {
    pub(crate) fn changes(&self) -> bool {
        !self.key.same(&self.before, &self.after)
    }

    pub fn switched_on(&self) -> Option<bool> {
        self.key.switch(&self.after)
    }
}

impl Edit {
    fn same_settings(&self, changes: &[Change]) -> bool {
        self.changes.len() == changes.len()
            && self
                .changes
                .iter()
                .zip(changes)
                .all(|(this, other)| this.key == other.key)
    }
}

pub struct SettingsEdited(pub Edit);

impl EventEmitter<SettingsEdited> for AppSettings {}

struct Save {
    sent: SettingsFields,
    base: SettingsFields,
}

const CLOSED: kchess_ui::text::Message = text::services::THE_SETTINGS_WRITER_STOPPED;

pub struct SettingsChanged;

impl EventEmitter<SettingsChanged> for AppSettings {}

#[derive(Clone)]
pub struct SettingsHandle(pub Entity<AppSettings>);

impl Global for SettingsHandle {}

#[cfg(any(test, feature = "test-support"))]
pub fn init_for_tests(cx: &mut App) -> Entity<AppSettings> {
    let (writes, _) = Writer::queued(CLOSED.as_str());
    let stored = defaults();
    let entity = cx.new(|_| AppSettings {
        settings: stored.clone(),
        queued: stored.clone(),
        stored,
        custom_themes: Vec::new(),
        themes_dir: String::new(),
        theme_problems: Vec::new(),
        dirty: false,
        pending: 0,
        failed: false,
        save_soon: Default::default(),
        writes,
        reads: Reads::default(),
        last_edit: None,
        edits: 0,
    });
    cx.set_global(SettingsHandle(entity.clone()));
    entity
}

#[cfg(any(test, feature = "test-support"))]
fn defaults() -> SettingsFields {
    kchess_contracts::defaults::default_settings().into_inner()
}

pub fn init(settings: Settings, themes: Result<CustomThemeReport, CoreError>, cx: &mut App) {
    let report = themes.warn_on_err().unwrap_or_else(|| CustomThemeReport {
        themes: Vec::new(),
        dir: String::new(),
        problems: Vec::new(),
    });
    let (stored, results) = mpsc::unbounded();
    let saving = Saving {
        core: Arc::clone(&cx.global::<AppCore>().bridge),
        failed: None,
        stored,
    };
    let writes = Writer::start(saving, CLOSED.as_str(), cx);
    let settings = settings.into_inner();
    let entity = cx.new(|_| AppSettings {
        stored: settings.clone(),
        queued: settings.clone(),
        settings,
        custom_themes: report.themes,
        themes_dir: report.dir,
        theme_problems: report.problems,
        dirty: false,
        pending: 0,
        failed: false,
        save_soon: Default::default(),
        writes,
        reads: Reads::default(),
        last_edit: None,
        edits: 0,
    });
    show_saves(entity.downgrade(), results, cx);
    crate::quit::on_quit(cx, {
        let entity = entity.clone();
        move |cx| Some(entity.update(cx, |settings, _| settings.flushed()))
    });
    cx.set_global(SettingsHandle(entity.clone()));
    let events = cx.global::<AppCore>().events.clone();
    cx.subscribe(&events, {
        let entity = entity.clone();
        move |_, event: &ClientEvent, cx| {
            if matches!(
                event,
                ClientEvent::Event(CoreEvent::SettingsSaved(_)) | ClientEvent::Reconnected
            ) {
                reload(&entity, cx);
            }
        }
    })
    .detach();
}

pub fn reload(entity: &Entity<AppSettings>, cx: &mut App) {
    entity.update(cx, |this, cx| this.reload(cx));
}

impl AppSettings {
    fn reload(&mut self, cx: &mut gpui_kit::Context<Self>) {
        let (read, sent) = (self.reads.start(), self.sent());
        cx.spawn(async move |entity, cx| {
            let _ = sent.await;
            let (settings, themes) = cx.update(|cx| {
                let core = cx.global::<AppCore>().clone();
                (
                    core.request(DesktopSettings {}),
                    core.request(CustomThemes {}),
                )
            });
            let settings = settings.await;
            let themes = themes.await;
            entity
                .update(cx, |this, cx| {
                    match this.reads.answer(read) {
                        Answer::Show => {}
                        Answer::Again => return this.reload(cx),
                        Answer::Superseded => return,
                    }
                    match settings {
                        Ok(settings) => {
                            let settings = settings.into_inner();
                            this.settings = if this.dirty {
                                adopt(&this.settings, &this.stored, &settings)
                            } else {
                                settings.clone()
                            };
                            this.stored = settings;
                        }
                        Err(cause) => crate::log::write(
                            Level::Warn,
                            "settings",
                            &format!("Loading settings failed: {}", cause.message),
                        ),
                    }
                    match themes {
                        Ok(report) => {
                            this.custom_themes = report.themes;
                            this.themes_dir = report.dir;
                            this.theme_problems = report.problems;
                        }
                        Err(cause) => crate::log::write(
                            Level::Warn,
                            "themes",
                            &format!("Loading custom themes failed: {}", cause.message),
                        ),
                    }
                    cx.emit(SettingsChanged);
                    cx.notify();
                })
                .ok();
        })
        .detach();
    }
}

struct Saving {
    core: Arc<CoreBridge>,
    failed: Option<(SettingsFields, SettingsFields, String)>,
    stored: mpsc::UnboundedSender<(SettingsFields, Result<SettingsFields, CoreError>)>,
}

impl Store for Saving {
    type Write = Save;

    async fn write(&mut self, Save { sent, base }: Save) {
        let base = rebased(base, self.failed.as_ref());
        let saved = self
            .core
            .request(calls::build(|| {
                Ok(SaveDesktopSettings {
                    settings: Settings::new(sent.clone())?,
                    base: Some(Settings::new(base.clone())?),
                })
            }))
            .await
            .map(Settings::into_inner);
        self.failed = saved
            .as_ref()
            .err()
            .map(|cause| (sent.clone(), base, cause.message.clone()));
        let _ = self.stored.unbounded_send((sent, saved));
    }

    async fn flush(&mut self, _retry: bool) -> Saved {
        match &self.failed {
            Some((_, _, cause)) => Err(text::services::settings_could_not_be_saved(cause)),
            None => Ok(()),
        }
    }
}

fn show_saves(
    entity: WeakEntity<AppSettings>,
    mut results: mpsc::UnboundedReceiver<(SettingsFields, Result<SettingsFields, CoreError>)>,
    cx: &mut App,
) {
    cx.spawn(async move |cx| {
        while let Some((sent, saved)) = results.next().await {
            entity
                .update(cx, |this, cx| {
                    this.pending = this.pending.saturating_sub(1);
                    let unchanged = this.settings == sent;
                    this.failed = saved.is_err();
                    match saved {
                        Ok(stored) => {
                            if unchanged {
                                this.dirty = this.save_soon.is_pending() || this.pending > 0;
                                this.settings = stored.clone();
                            } else {
                                this.settings = adopt(&this.settings, &sent, &stored);
                            }
                            this.stored = stored;
                        }
                        Err(cause) => {
                            crate::log::write(
                                Level::Warn,
                                "settings",
                                &format!("Saving settings failed: {}", cause.message),
                            );
                            this.dirty = true;
                            this.reload(cx);
                        }
                    }
                    cx.emit(SettingsChanged);
                    cx.notify();
                })
                .ok();
        }
    })
    .detach();
}

impl AppSettings {
    #[doc(hidden)]
    pub fn update(
        &mut self,
        change: impl FnOnce(&mut SettingsFields),
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        let edit = self.record(
            changes(&before, &self.settings),
            cx.background_executor().now(),
        );
        cx.emit(SettingsEdited(edit));
        self.edited(cx);
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn last_edit(&self) -> Option<&Edit> {
        self.last_edit.as_ref()
    }

    fn undo(&mut self, id: u64, cx: &mut gpui_kit::Context<Self>) {
        let Some(edit) = self.last_edit.take_if(|edit| edit.id == id) else {
            return;
        };
        let restored = restored(&self.settings, &edit.changes);
        if restored != self.settings {
            self.settings = restored;
            self.edited(cx);
        }
    }

    fn record(&mut self, changes: Vec<Change>, now: Instant) -> Edit {
        self.edits += 1;
        let joined = self.last_edit.take().and_then(|last| {
            if !last.same_settings(&changes) || now.duration_since(last.at) >= EDIT_WINDOW {
                return None;
            }
            let joined: Vec<Change> = last
                .changes
                .into_iter()
                .zip(&changes)
                .map(|(first, next)| Change {
                    after: next.after.clone(),
                    ..first
                })
                .collect();
            joined.iter().any(Change::changes).then_some(joined)
        });
        let edit = Edit {
            id: self.edits,
            changes: joined.unwrap_or(changes),
            at: now,
        };
        self.last_edit = Some(edit.clone());
        edit
    }

    fn edited(&mut self, cx: &mut gpui_kit::Context<Self>) {
        self.dirty = true;
        cx.emit(SettingsChanged);
        cx.notify();
        self.save_soon
            .restart(SAVE_DELAY, cx, |this, _| this.save_now());
    }

    fn save_now(&mut self) {
        self.save_soon.cancel();
        self.reads.edited();
        let base = if self.pending > 0 {
            self.queued.clone()
        } else {
            self.stored.clone()
        };
        self.pending += 1;
        self.queued = self.settings.clone();
        self.writes.send(Save {
            sent: self.settings.clone(),
            base,
        });
    }

    fn flushed(&mut self) -> BoxedSave {
        if self.save_soon.is_pending() || (self.failed && self.dirty) {
            self.save_now();
        }
        self.sent()
    }

    fn sent(&self) -> BoxedSave {
        self.writes.written()
    }
}

fn rebased(
    base: SettingsFields,
    failed: Option<&(SettingsFields, SettingsFields, String)>,
) -> SettingsFields {
    match failed {
        Some((sent, failed_base, _)) if *sent == base => failed_base.clone(),
        _ => base,
    }
}

fn adopt(shown: &SettingsFields, stored: &SettingsFields, next: &SettingsFields) -> SettingsFields {
    let mut merged = shown.clone();
    for key in SettingKey::ALL {
        if key.same(shown, stored) {
            key.copy(next, &mut merged);
        }
    }
    merged
}

pub fn changes(before: &SettingsFields, after: &SettingsFields) -> Vec<Change> {
    kchess_contracts::setting_key::changed(before, after)
        .map(|key| Change {
            key,
            before: before.clone(),
            after: after.clone(),
        })
        .collect()
}

fn restored(settings: &SettingsFields, changes: &[Change]) -> SettingsFields {
    let mut shown = settings.clone();
    for change in changes {
        if change.key.same(settings, &change.after) {
            change.key.copy(&change.before, &mut shown);
        }
    }
    shown
}

pub fn reset(
    settings: &SettingsFields,
    defaults: &SettingsFields,
    keys: &[SettingKey],
) -> SettingsFields {
    let mut shown = settings.clone();
    for key in keys {
        key.copy(defaults, &mut shown);
    }
    shown
}

pub fn frontend(cx: &App) -> &kchess_contracts::types::FrontendPreferences {
    &cx.global::<SettingsHandle>().0.read(cx).settings.frontend
}

pub fn change(cx: &mut App, change: impl FnOnce(&mut SettingsFields) + 'static) {
    let handle = cx.global::<SettingsHandle>().0.clone();
    handle.update(cx, |settings, cx| settings.update(change, cx));
}

pub fn undo(cx: &mut App, id: u64) {
    let handle = cx.global::<SettingsHandle>().0.clone();
    handle.update(cx, |settings, cx| settings.undo(id, cx));
}

pub fn flush(cx: &mut App) -> BoxedSave {
    let handle = cx.global::<SettingsHandle>().0.clone();
    handle.update(cx, |settings, _| settings.flushed())
}
