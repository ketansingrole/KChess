use kchess_contracts::calls;
use std::collections::VecDeque;
use std::rc::Rc;

use gpui_kit::{App, AppContext as _, Context, Entity, Global, Subscription};
use kchess_contracts::Level;
use kchess_contracts::check::{Fen, Moves};
use kchess_contracts::types::{ReviewCurrent, ReviewSide, ReviewStatus, StoredReview};
use kchess_ui::text::{self, Count};

use crate::core::{AppCore, ClientEvent, CoreEvent};

const REVIEWS_KEPT_IN_MEMORY: usize = 24;

#[derive(Default)]
pub struct ReviewCache {
    reviews: VecDeque<Rc<StoredReview>>,
    pinned: String,
}

impl ReviewCache {
    pub(crate) fn get(&self, key: &str) -> Option<&StoredReview> {
        self.shared(key).map(|review| &**review)
    }

    pub(crate) fn shared(&self, key: &str) -> Option<&Rc<StoredReview>> {
        self.reviews.iter().find(|review| review.key == key)
    }

    pub fn remember(&mut self, review: StoredReview) {
        self.reviews.retain(|known| known.key != review.key);
        self.reviews.push_back(Rc::new(review));
        while self.reviews.len() > REVIEWS_KEPT_IN_MEMORY {
            let Some(index) = self
                .reviews
                .iter()
                .position(|known| known.key != self.pinned)
            else {
                break;
            };
            self.reviews.remove(index);
        }
    }
}

pub struct ReviewStore {
    pub cache: ReviewCache,
    pub status: ReviewStatus,
    status_events: u64,
    _events: Subscription,
}

#[derive(Clone)]
pub struct ReviewHandle(pub Entity<ReviewStore>);

impl Global for ReviewHandle {}

pub fn init(cx: &mut App) {
    let events = cx.global::<AppCore>().events.clone();
    let store = cx.new(|cx: &mut Context<ReviewStore>| ReviewStore {
        cache: ReviewCache::default(),
        status: ReviewStatus::default(),
        status_events: 0,
        _events: cx.subscribe(&events, |this, _, event: &ClientEvent, cx| match event {
            ClientEvent::Event(CoreEvent::ReviewUpdate(update)) => {
                this.cache.remember(update.review.clone());
                cx.notify();
            }
            ClientEvent::Event(CoreEvent::ReviewStatus(status)) => {
                this.status_events += 1;
                this.status = status.clone();
                cx.notify();
            }
            ClientEvent::Reconnected => this.resynchronize(cx),
            _ => {}
        }),
    });
    store.update(cx, |store, cx| store.read_status(cx));
    cx.set_global(ReviewHandle(store));
}

impl ReviewStore {
    #[cfg(any(test, feature = "test-support"))]
    pub fn status_events(&self) -> u64 {
        self.status_events
    }

    fn read_status(&mut self, cx: &mut Context<Self>) {
        let events_before_read = self.status_events;
        let status = cx.global::<AppCore>().request(calls::ReviewStatus {});
        cx.spawn(async move |this, cx| match status.await {
            Ok(status) => {
                this.update(cx, |store, cx| {
                    if store.status_events == events_before_read {
                        store.status = status;
                        cx.notify();
                    }
                })
                .ok();
            }
            Err(cause) => crate::log::write(
                Level::Warn,
                "review",
                &format!("reading review status failed: {}", cause.message),
            ),
        })
        .detach();
    }

    fn resynchronize(&mut self, cx: &mut Context<Self>) {
        self.read_status(cx);
        let Some(review) = self.cache.get(&self.cache.pinned).cloned() else {
            return;
        };
        if review.complete {
            return;
        }
        let found = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::ReviewGet {
                fen: Fen::new(review.fen.clone())?,
                moves: Moves::new(review.moves.clone())?,
                variant: None,
            })
        }));
        cx.spawn(async move |this, cx| match found.await {
            Ok(Some(found)) => {
                this.update(cx, |store, cx| {
                    let known = store.cache.get(&found.key);
                    if known.is_none_or(|known| known.updated_at == review.updated_at) {
                        store.cache.remember(found);
                        cx.notify();
                    }
                })
                .ok();
            }
            Ok(_) => {}
            Err(cause) => crate::log::write(
                Level::Warn,
                "review",
                &format!("reloading review failed: {}", cause.message),
            ),
        })
        .detach();
    }

    pub fn get(&self, key: &str) -> Option<&StoredReview> {
        self.cache.get(key)
    }

    pub fn shared(&self, key: &str) -> Option<Rc<StoredReview>> {
        self.cache.shared(key).cloned()
    }

    pub fn pin(&mut self, key: &str) {
        self.cache.pinned = key.to_string();
    }

    pub fn progress(&self, key: &str) -> Option<&ReviewCurrent> {
        self.status
            .current
            .as_ref()
            .filter(|current| current.key == key)
    }

    pub fn failure(&self, key: &str) -> Option<String> {
        self.status
            .failed
            .as_ref()
            .filter(|failed| failed.key == key)
            .map(|failed| kchess_ui::text::said(&failed.message))
    }
}

pub fn judgment_counts(side: &ReviewSide) -> Vec<(&'static str, String)> {
    [
        (
            "blunder",
            side.blunder,
            text::board::blunders_count as fn(Count) -> String,
        ),
        ("mistake", side.mistake, text::board::mistakes_count),
        (
            "inaccuracy",
            side.inaccuracy,
            text::board::inaccuracies_count,
        ),
    ]
    .into_iter()
    .filter(|(_, count, _)| *count > 0)
    .map(|(judgment, count, counted)| (judgment, counted(Count::from(count))))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judgments_are_counted_in_the_chosen_language() {
        use kchess_ui::text::{Language, use_language_on_this_thread};
        let side = ReviewSide {
            blunder: 2,
            mistake: 1,
            inaccuracy: 1,
            ..ReviewSide::default()
        };
        let said = |language| {
            use_language_on_this_thread(Some(language));
            judgment_counts(&side)
                .into_iter()
                .map(|(_, text)| text)
                .collect::<Vec<_>>()
        };
        let (english, german) = (said(Language::English), said(Language::German));
        use_language_on_this_thread(None);
        assert_eq!(english, ["2 blunders", "1 mistake", "1 inaccuracy"]);
        assert_eq!(german, ["2 Patzer", "1 Fehler", "1 Ungenauigkeit"]);
    }
}
