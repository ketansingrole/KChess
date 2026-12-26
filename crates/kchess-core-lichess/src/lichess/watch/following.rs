use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use kchess_contracts::CoreEvent;
use kchess_contracts::types::{FollowedGameStarted, PresenceReport};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use crate::host::{Host, Level};
use crate::lichess::online::OnlineSession;
use crate::store::{Database, games};

pub(crate) const EVERY: Duration = Duration::from_secs(60);
pub(crate) const PER_REQUEST: usize = 100;

pub(crate) type Seen = HashMap<String, Option<String>>;

pub(crate) fn look(
    seen: &mut Seen,
    players: &[String],
    report: &PresenceReport,
) -> Vec<FollowedGameStarted> {
    let mut started = Vec::new();
    seen.retain(|key, _| players.iter().any(|name| name.to_lowercase() == *key));
    for name in players {
        let key = name.to_lowercase();
        let Some(presence) = report.users.get(&key) else {
            continue;
        };
        let game = presence.playing_id.clone().filter(|_| presence.playing);
        match seen.get(&key) {
            None => {
                seen.insert(key, game);
            }
            Some(last) => {
                if let Some(game) = game
                    && last.as_ref() != Some(&game)
                {
                    seen.insert(key, Some(game.clone()));
                    started.push(FollowedGameStarted {
                        username: name.clone(),
                        game_id: game,
                    });
                }
            }
        }
    }
    started
}

#[derive(Default)]
pub struct FollowingWatch {
    started: AtomicBool,
}

pub struct Watching {
    pub database: Arc<Database>,
    pub online: OnlineSession,
    pub host: Arc<dyn Host>,
    pub lifetime: CancellationToken,
}

impl FollowingWatch {
    pub fn start(&self, tracker: &TaskTracker, watching: Watching) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        tracker.spawn(run(watching));
    }
}

async fn players(database: &Arc<Database>) -> kchess_contracts::error::Result<Vec<String>> {
    database
        .read_async(|ctx| {
            let settings = games::get_settings(ctx.db)?.into_inner().frontend;
            if !(settings.notifications_enabled && settings.notify_following) {
                return Ok(Vec::new());
            }
            Ok(games::load_app_data(ctx.db)?
                .accounts
                .into_iter()
                .filter(|account| !account.connected && account.game_alerts)
                .map(|account| account.username)
                .collect())
        })
        .await
}

async fn run(watching: Watching) {
    let Watching {
        database,
        online,
        host,
        lifetime,
    } = watching;
    let mut seen = Seen::new();
    let mut failures = 0u32;
    loop {
        let players = players(&database).await.unwrap_or_else(|cause| {
            host.log(
                Level::Warn,
                "following",
                &format!("Following list unreadable: {}", cause.message),
            );
            Vec::new()
        });
        if players.is_empty() {
            seen.clear();
        }
        let mut wait = EVERY;
        for chunk in players.chunks(PER_REQUEST) {
            if lifetime.is_cancelled() {
                return;
            }
            let ids: Vec<String> = chunk.iter().map(|name| name.to_lowercase()).collect();
            match online.fetch_presence(&ids, "").await {
                Ok(report) => {
                    failures = 0;
                    for started in look(&mut seen, &players, &report) {
                        host.emit(CoreEvent::FollowedGameStarted(started));
                    }
                }
                Err(cause) => {
                    failures += 1;
                    if !cause.aborted {
                        host.log(
                            Level::Warn,
                            "following",
                            &format!("Following list's status unavailable: {}", cause.message),
                        );
                    }
                    wait = super::alerts::retry_after(failures).max(EVERY);
                    break;
                }
            }
        }
        tokio::select! {
            () = lifetime.cancelled() => return,
            () = tokio::time::sleep(wait) => {}
        }
    }
}
