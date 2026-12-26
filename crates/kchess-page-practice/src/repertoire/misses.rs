use super::Repertoire;
use crate::core::AppCore;
use gpui_kit::*;
use kchess_contracts::check::{MissCounts, Position, RepertoireKey};
use kchess_contracts::types::{Keyed, Library, RepertoireMisses};
use kchess_contracts::{Level, calls};
use kchess_ui::notice::Notice;
use kchess_ui::notice::PushNotice as _;
use kchess_ui::text;

impl Repertoire {
    pub(super) fn load_misses(&mut self, cx: &mut Context<Self>) {
        let turn = self.misses_read.start();
        let library = cx.global::<AppCore>().lookup(calls::PracticeLibrary {});
        let task = cx.spawn(async move |this, cx| match library.await {
            Ok(library) => {
                this.update(cx, |this, cx| this.adopt_misses(turn, library, cx))
                    .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                "repertoire",
                &format!("Reading the missed moves failed: {}", cause.message),
            ),
        });
        self.misses_read.hold(task);
    }

    fn adopt_misses(
        &mut self,
        turn: crate::loading::Turn,
        library: Library,
        cx: &mut Context<Self>,
    ) {
        if !self.misses_read.is_current(turn) {
            return;
        }
        self.misses = library.repertoire_misses;
        self.schedule = library.repertoire_schedule;
        self.start_due_line_if_nothing_drilled(cx);
        cx.notify();
    }

    fn start_due_line_if_nothing_drilled(&mut self, cx: &mut Context<Self>) {
        if self.target.is_none() && self.correct + self.wrong == 0 && self.due_line(cx).is_some() {
            self.start_line(cx);
        }
    }

    pub(super) fn record_miss(&mut self, fen: String, cx: &mut Context<Self>) {
        let key = self.miss_key(cx);
        let table = self.misses.entry(&key);
        let count = table
            .get(&fen)
            .and_then(serde_json::Number::as_f64)
            .unwrap_or(0.)
            + 1.;
        table.insert(fen.clone(), serde_json::Number::from(count as u64));
        let saved = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::RecordRepertoireMiss {
                key: RepertoireKey::new(key)?,
                fen: Position::new(fen)?,
            })
        }));
        self.keep_misses(saved, text::practice::SAVING_A_REPERTOIRE_MISS.as_str(), cx);
    }

    pub(super) fn has_misses(&self, cx: &App) -> bool {
        self.misses
            .get(&self.miss_key(cx))
            .is_some_and(|table| !table.is_empty())
    }

    pub(super) fn clear_misses(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.miss_key(cx);
        self.misses.0.retain(|(table, _)| *table != key);
        let turn = self.misses_read.start();
        cx.notify();
        let cleared = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ClearRepertoireMisses {
                key: RepertoireKey::new(key.clone())?,
            })
        }));
        let window_handle = window.window_handle();
        cx.spawn(async move |this, cx| {
            let cleared = match cleared.await {
                Ok(cleared) => cleared,
                Err(cause) => {
                    crate::log::write(
                        Level::Warn,
                        "studies",
                        &format!("clearing repertoire misses failed: {}", cause.message),
                    );
                    return;
                }
            };
            let forgotten: Keyed<f64> = Keyed(
                cleared
                    .removed
                    .0
                    .into_iter()
                    .map(|(fen, count)| (fen, count.as_f64().unwrap_or(0.)))
                    .collect(),
            );
            window_handle
                .update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        if this.misses_read.is_current(turn) {
                            this.misses = cleared.misses;
                        }
                        if !forgotten.is_empty() {
                            this.offer_undo(key, forgotten, window, cx);
                        }
                        cx.notify();
                    })
                    .ok();
                })
                .ok();
        })
        .detach();
    }

    fn offer_undo(
        &mut self,
        key: String,
        forgotten: Keyed<f64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = cx.entity().downgrade();
        window.push_notice(
            Notice::new()
                .title(text::practice::MISTAKES_FORGOTTEN)
                .action(
                    "undo-forget-mistakes",
                    text::practice::UNDO.as_str(),
                    move |_, cx| {
                        let (key, forgotten) = (key.clone(), forgotten.clone());
                        page.update(cx, |page, cx| {
                            let saved = cx.global::<AppCore>().request(calls::build(|| {
                                Ok(calls::RestoreRepertoireMisses {
                                    key: RepertoireKey::new(key)?,
                                    misses: MissCounts::new(forgotten)?,
                                })
                            }));
                            page.keep_misses(
                                saved,
                                text::practice::RESTORING_REPERTOIRE_MISSES.as_str(),
                                cx,
                            );
                        })
                        .ok();
                    },
                ),
            cx,
        );
    }

    fn keep_misses(
        &mut self,
        saved: impl std::future::Future<Output = Result<RepertoireMisses, kchess_contracts::CoreError>>
        + 'static,
        what: &'static str,
        cx: &mut Context<Self>,
    ) {
        let turn = self.misses_read.start();
        cx.spawn(async move |this, cx| match saved.await {
            Ok(misses) => {
                this.update(cx, |this, cx| {
                    if !this.misses_read.is_current(turn) {
                        return;
                    }
                    this.misses = misses;
                    cx.notify();
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                "studies",
                &format!("{what} failed: {}", cause.message),
            ),
        })
        .detach();
    }
}
