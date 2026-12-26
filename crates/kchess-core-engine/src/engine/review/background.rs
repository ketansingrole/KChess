use std::sync::Arc;

use kchess_domain::named::Named;
use kchess_domain::perf::Perf;
use kchess_domain::variant::Variant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use super::pump::{host_log, host_of, show_no_progress};
use super::request::job_for;
use super::{
    GameToReview, Job, Pause, RECENT_MS, ReviewAuto, ReviewHost, ReviewRequestFields,
    ReviewSettings, Reviewer, Shared, StoredReview,
};
use crate::host::Level;
use crate::tasks::{aborted, lock};
use crate::time::now_ms;
use kchess_contracts::error::Result;

pub(super) fn synced_variant(perf: &Named<Perf>) -> Option<Variant> {
    match perf.known()? {
        Perf::Speed(_) => Some(Variant::Standard),
        Perf::Variant(variant) => {
            (variant == Variant::Chess960 || variant.fairy_name().is_some()).then_some(variant)
        }
    }
}

pub(super) async fn background_block(s: &Arc<Shared>) -> Result<Option<Pause>> {
    let Some(host) = host_of(s) else {
        return Ok(Some(Pause::Off));
    };
    let settings = host.settings().await?;
    if settings.review_auto == ReviewAuto::Off {
        return Ok(Some(Pause::Off));
    }
    if let Some(busy) = host.busy() {
        return Ok(Some(busy));
    }
    if !settings.review_on_battery && s.ctx.scheduler.on_battery() {
        return Ok(Some(Pause::Battery));
    }
    Ok(None)
}

pub(super) struct Lookup {
    epoch: u64,
    account: String,
    ids: Vec<String>,
    ended: CancellationToken,
    answer: AbortOnDropHandle<Result<Vec<StoredReview>>>,
}

impl Lookup {
    fn begin(
        host: &Arc<dyn ReviewHost>,
        epoch: u64,
        unchecked: &[&GameToReview],
    ) -> Option<Lookup> {
        let account = unchecked.first()?.account.clone();
        let ids: Vec<String> = unchecked
            .iter()
            .filter(|game| game.account == account)
            .map(|game| game.id.clone())
            .collect();
        let (host, of, asked) = (Arc::clone(host), account.clone(), ids.clone());
        let ended = CancellationToken::new();
        let ending = ended.clone().drop_guard();
        let answer = crate::tasks::spawn(async move {
            let _ending = ending;
            host.fetch_lichess(&of, &asked).await
        });
        Some(Lookup {
            epoch,
            account,
            ids,
            ended,
            answer: AbortOnDropHandle::new(answer),
        })
    }

    pub(super) fn asking_about(&self, game: &str) -> Option<CancellationToken> {
        let asking = self.ids.iter().any(|id| id == game);
        asking.then(|| self.ended.clone())
    }
}

async fn shown(
    s: &Shared,
    host: &dyn ReviewHost,
    found: Vec<StoredReview>,
    current: &(dyn Fn() -> bool + Sync),
) -> Result<bool> {
    for review in found {
        let update = s.storage.write_review_if(review, current).await?;
        let Some(update) = update.filter(|_| current()) else {
            return Ok(false);
        };
        host.update(update);
    }
    Ok(current())
}

pub(super) async fn next_background_job(s: &Arc<Shared>) -> Result<Option<Arc<Job>>> {
    let current_epoch = |s: &Shared| lock(&s.state).review_epoch;
    loop {
        let epoch = current_epoch(s);
        let current = || epoch == current_epoch(s);
        let Some(host) = host_of(s) else {
            return Ok(None);
        };
        let settings = host.settings().await?;
        if epoch != current_epoch(s) {
            return Ok(None);
        }
        let accounts = host.accounts().await?;
        if epoch != current_epoch(s) {
            return Ok(None);
        }
        let games = reviewable_games(s, &accounts, &settings).await?;
        if !current() {
            return Ok(None);
        }
        lock(&s.state).waiting_background = games.len();
        let unchecked: Vec<&GameToReview> = games.iter().filter(|game| !game.checked).collect();
        let begun = lock(&s.state).lookup.take();
        let lookup = begun
            .filter(|lookup| lookup.epoch == epoch)
            .or_else(|| Lookup::begin(&host, epoch, &unchecked));
        if let Some(mut lookup) = lookup {
            show_no_progress(s);
            let answer = tokio::select! {
                biased;
                answer = &mut lookup.answer => answer.map_err(|_| aborted())?,
                () = s.changed.notified() => {
                    let mut state = lock(&s.state);
                    if state.review_epoch != epoch {
                        return Ok(None);
                    }
                    state.lookup = Some(lookup);
                    return Ok(None);
                }
            };
            let Lookup { account, ids, .. } = lookup;
            match answer {
                Ok(found) => {
                    if !shown(s, host.as_ref(), found, &current).await? {
                        return Ok(None);
                    }
                }
                Err(cause) => {
                    host_log(
                        s,
                        Level::Warn,
                        &format!(
                            "Lichess review lookup failed, reviewing locally: {account} {cause}"
                        ),
                    );
                    if epoch != current_epoch(s) {
                        return Ok(None);
                    }
                    if !s.storage.mark_checked_if(&ids, &current).await? {
                        return Ok(None);
                    }
                }
            }
            continue;
        }
        for game in games {
            match job_for(&review_request(&game), true, 0)? {
                Some(job) => {
                    let existing = s.storage.read_review(&job.key).await?;
                    if !current() {
                        return Ok(None);
                    }
                    if let Some(existing) = existing.filter(|review| review.complete) {
                        let linked = StoredReview {
                            game_id: Some(game.id.clone()),
                            ..existing
                        };
                        if s.storage.write_review_if(linked, &current).await?.is_none() {
                            return Ok(None);
                        }
                        continue;
                    }
                    return Ok(Some(Arc::new(job)));
                }
                None => {
                    lock(&s.state).skipped.insert(game.id.clone());
                }
            }
        }
        lock(&s.state).waiting_background = 0;
        return Ok(None);
    }
}

pub(super) async fn reviewable_games(
    s: &Shared,
    accounts: &[String],
    settings: &ReviewSettings,
) -> Result<Vec<GameToReview>> {
    let since = if settings.review_auto == ReviewAuto::Recent {
        now_ms() - RECENT_MS
    } else {
        0
    };
    let (skipped, not_starting) = {
        let state = lock(&s.state);
        (state.skipped.clone(), state.not_starting.clone())
    };
    let mut games = Vec::new();
    for game in s.storage.games_to_review(accounts, since).await? {
        if !skipped.contains(&game.id)
            && synced_variant(&game.perf)
                .is_some_and(|variant| !not_starting.contains(&Reviewer::of(variant)))
        {
            games.push(game);
        }
    }
    Ok(games)
}

pub(super) fn review_request(game: &GameToReview) -> ReviewRequestFields {
    let synced = synced_variant(&game.perf);
    let (fen, moves) = match synced {
        Some(Variant::Standard) | None => {
            kchess_domain::review::lichess_line(&game.moves, game.pgn.as_deref(), None)
        }
        Some(variant) => {
            kchess_domain::review::lichess_line_in(variant, &game.moves, game.pgn.as_deref())
                .unwrap_or_default()
        }
    };
    let variant = synced.filter(|variant| variant.fairy_name().is_some());
    ReviewRequestFields {
        fen,
        moves,
        game_id: Some(game.id.clone()),
        account: Some(game.account.clone()),
        variant,
    }
}
