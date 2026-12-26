use kchess_contracts::check::{
    DatabaseName, GameId, LeaderCount, LichessId, OptionalAccount, ResultCount, RoundDate,
    StandingPage, TeamId, TeamIds, TournamentId, TournamentPassword, Username,
};
use kchess_contracts::core_api::TournamentsApi;
use kchess_contracts::done_or_reconnect;
use kchess_contracts::types::JoinedTournament;
use kchess_contracts::types::{
    BulkPairing, GameDbSaved, NewArena, NewBulkPairing, NewSwiss, PlayedTournament, Reply,
    TeamStanding, TournamentDetail, TournamentList, TournamentStanding, TournamentStatus,
    TournamentSummary, TournamentSystem,
};

use crate::core::Core;
use crate::host::Level;
use crate::lichess::online::OnlineSession;
use crate::lichess::online::session::RETRY;
use crate::lichess::tournaments;
use crate::store::Database;
use crate::store::library;
use crate::time::now_ms;
use kchess_contracts::error::{CoreError, Result};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(crate) struct MembershipChanges(Mutex<HashMap<String, u64>>);

impl MembershipChanges {
    fn key(system: TournamentSystem, id: &str, account: Option<&str>) -> String {
        match account {
            Some(account) => format!("{system:?}/{id}/{}", account.to_ascii_lowercase()),
            None => format!("{system:?}/{id}"),
        }
    }

    fn seen(&self, system: TournamentSystem, id: &str, account: &str) -> u64 {
        let counts = crate::tasks::lock(&self.0);
        let count = |account| {
            counts
                .get(&Self::key(system, id, account))
                .copied()
                .unwrap_or(0)
        };
        count(None) + count(Some(account))
    }

    fn unchanged(&self, system: TournamentSystem, id: &str, account: &str, seen: u64) -> bool {
        self.seen(system, id, account) == seen
    }

    fn changed(&self, system: TournamentSystem, id: &str, account: Option<&str>) {
        *crate::tasks::lock(&self.0)
            .entry(Self::key(system, id, account))
            .or_default() += 1;
    }
}

impl Core {
    pub(crate) async fn sync_arenas(&self) -> Result<()> {
        arenas_now(&self.database, self.services.online()).await
    }

    pub(crate) fn sync_arenas_later(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (database, online) = (Arc::clone(&self.database), self.services.online().clone());
        let host = Arc::clone(&self.host);
        crate::tasks::spawn_on(&runtime, async move {
            if let Err(cause) = arenas_now(&database, &online).await {
                host.log(
                    Level::Warn,
                    "tournaments",
                    &format!("The joined arenas could not be read: {}", cause.message),
                );
            }
        });
    }

    fn learn_end_later(&self, entry: JoinedTournament) {
        let (system, id, account) = (entry.system, entry.id.clone(), entry.account.clone());
        let seen = self.memberships.seen(system, &id, &account);
        let lichess = Arc::clone(self.services.lichess());
        let (database, memberships) = (Arc::clone(&self.database), Arc::clone(&self.memberships));
        let (online, host) = (self.services.online().clone(), Arc::clone(&self.host));
        crate::tasks::spawn(async move {
            let read = RETRY
                .run_after_a_failure(CoreError::is_transient, || {
                    tournaments::tournament(&lichess, system, &id, &account, 1)
                })
                .await;
            let Ok(detail) = read else {
                return;
            };
            let Some(until) = detail.summary.finishes_at else {
                return;
            };
            let entry = JoinedTournament {
                name: detail.summary.name,
                until: until as f64,
                ..entry
            };
            let written = database
                .write_async(move |ctx| {
                    if !memberships.unchanged(system, &entry.id, &entry.account, seen) {
                        return Ok(());
                    }
                    let now = now_ms() as f64;
                    let still = library::joined_tournaments(ctx.host, ctx.db, now)?
                        .iter()
                        .any(|kept| {
                            kept.system == system
                                && kept.id == entry.id
                                && kept.joined_by(&entry.account)
                        });
                    if still {
                        library::remember_tournament(ctx.host, ctx.db, &entry, now)?;
                    }
                    Ok(())
                })
                .await;
            if let Err(cause) = async {
                written?;
                arenas_now(&database, &online).await
            }
            .await
            {
                host.log(
                    Level::Warn,
                    "tournaments",
                    &format!(
                        "The joined event's end could not be kept: {}",
                        cause.message
                    ),
                );
            }
        });
    }

    async fn forget_tournament(
        &self,
        system: TournamentSystem,
        id: &str,
        account: Option<&str>,
        unchanged_since: Option<u64>,
        counted: Forget,
    ) -> Result<()> {
        let id = id.to_owned();
        let account = account.map(str::to_owned);
        let memberships = Arc::clone(&self.memberships);
        self.database
            .write_async(move |ctx| {
                let unchanged = |seen| {
                    let account = account.as_deref().unwrap_or_default();
                    memberships.unchanged(system, &id, account, seen)
                };
                if unchanged_since.is_some_and(|seen| !unchanged(seen)) {
                    return Ok(());
                }
                library::forget_tournament(ctx.host, ctx.db, system, &id, account.as_deref())?;
                if counted == Forget::Change {
                    memberships.changed(system, &id, account.as_deref());
                }
                Ok(())
            })
            .await?;
        self.sync_arenas().await
    }
}

async fn arenas_now(database: &Arc<Database>, online: &OnlineSession) -> Result<()> {
    let read = online.arenas_reading();
    let now = now_ms() as f64;
    let joined = database
        .read_async(move |ctx| library::joined_tournaments(ctx.host, ctx.db, now))
        .await?;
    let arenas = joined
        .into_iter()
        .filter(|entry| entry.system == TournamentSystem::Arena)
        .map(|entry| entry.until)
        .collect();
    online.set_arenas(read, arenas);
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Forget {
    Change,
    Lookup,
}

fn done(reply: Result<Reply<()>>) -> Result<Reply<bool>> {
    Ok(reply?.map(|()| true))
}

impl TournamentsApi for Core {
    async fn tournaments(&self, account: OptionalAccount) -> Result<TournamentList> {
        tournaments::tournaments(self.services.lichess(), account.as_str()).await
    }

    async fn tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: OptionalAccount,
        page: Option<StandingPage>,
    ) -> Result<TournamentDetail> {
        let page = page.map_or(1, |page| page.get() as u32);
        let lichess = self.services.lichess();
        let changes = self.memberships.seen(system, id.as_str(), account.as_str());
        let was_kept = if system == TournamentSystem::Arena && !account.is_empty() {
            let (tournament, name) = (id.as_str().to_owned(), account.as_str().to_owned());
            let now = now_ms() as f64;
            self.database
                .read_async(move |ctx| library::joined_tournaments(ctx.host, ctx.db, now))
                .await?
                .iter()
                .any(|entry| {
                    entry.system == system && entry.id == tournament && entry.joined_by(&name)
                })
        } else {
            false
        };
        let (detail, signed) =
            tournaments::tournament_signed(lichess, system, id.as_str(), account.as_str(), page)
                .await?;
        if detail.summary.status == TournamentStatus::Finished {
            self.forget_tournament(system, id.as_str(), None, None, Forget::Change)
                .await?;
        } else if system == TournamentSystem::Arena
            && was_kept
            && signed
            && detail.me.as_ref().is_none_or(|me| me.withdraw)
        {
            self.forget_tournament(
                system,
                id.as_str(),
                Some(account.as_str()),
                Some(changes),
                Forget::Lookup,
            )
            .await?;
        }
        Ok(detail)
    }

    async fn join_tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: Username,
        password: Option<TournamentPassword>,
        team: Option<TeamId>,
    ) -> Result<Reply<bool>> {
        let (id, name) = (id.into_string(), account.into_string());
        let password = password.as_ref().map(|password| password.as_str());
        let team = team.as_ref().map(|team| team.as_str());
        let lichess = self.services.lichess();
        let epoch = lichess.account_epoch(&name);
        let current = || lichess.account_epoch(&name) == epoch;
        let changes = self.memberships.seen(system, &id, &name);
        let result =
            done(tournaments::join_tournament(lichess, system, &id, &name, password, team).await)?;
        if result != Reply::Done(true) || !current() {
            return Ok(result);
        }
        self.services.online().stay_connected(&name);
        let now = now_ms();
        let mut entry = JoinedTournament {
            system,
            id: id.clone(),
            account: name.clone(),
            name: id.clone(),
            until: (now + 86_400_000i64) as f64,
        };
        let unknown_end = match tournaments::tournament(lichess, system, &id, &name, 1).await {
            Ok(detail) => {
                entry.name = detail.summary.name;
                if let Some(finishes_at) = detail.summary.finishes_at {
                    entry.until = finishes_at as f64;
                }
                false
            }
            Err(cause) => {
                self.host.log(
                    Level::Warn,
                    "tournaments",
                    &format!(
                        "Joined tournament details are unavailable: id={id} {}",
                        cause.message
                    ),
                );
                cause.is_transient()
            }
        };
        if !current() {
            return Ok(result);
        }
        let memberships = Arc::clone(&self.memberships);
        let kept = entry.clone();
        self.database
            .write_async(move |ctx| {
                if !memberships.unchanged(system, &entry.id, &entry.account, changes) {
                    return Ok(());
                }
                library::remember_tournament(ctx.host, ctx.db, &entry, now as f64)?;
                memberships.changed(system, &entry.id, Some(&entry.account));
                Ok(())
            })
            .await?;
        self.sync_arenas().await?;
        if unknown_end {
            self.learn_end_later(kept);
        }
        Ok(result)
    }

    async fn leave_tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: Username,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        let changes = self.memberships.seen(system, id.as_str(), account.as_str());
        let left =
            tournaments::leave_tournament(lichess, system, id.as_str(), account.as_str()).await;
        let result = done(left)?;
        if result == Reply::Done(true) {
            self.forget_tournament(
                system,
                id.as_str(),
                Some(account.as_str()),
                Some(changes),
                Forget::Change,
            )
            .await?;
        }
        Ok(result)
    }

    async fn create_tournament(
        &self,
        account: Username,
        arena: NewArena,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::create_tournament(lichess, account.as_str(), &arena).await
    }

    async fn update_tournament(
        &self,
        account: Username,
        id: TournamentId,
        arena: NewArena,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::update_tournament(lichess, account.as_str(), id.as_str(), &arena).await
    }

    async fn terminate_tournament(
        &self,
        system: TournamentSystem,
        id: TournamentId,
        account: Username,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        let result = done(
            tournaments::terminate_tournament(lichess, system, id.as_str(), account.as_str()).await,
        )?;
        if result == Reply::Done(true) {
            self.forget_tournament(system, id.as_str(), None, None, Forget::Change)
                .await?;
        }
        Ok(result)
    }

    async fn update_team_battle(
        &self,
        account: Username,
        id: TournamentId,
        teams: TeamIds,
        leaders: LeaderCount,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        done(
            tournaments::update_team_battle(
                lichess,
                account.as_str(),
                id.as_str(),
                teams.as_slice(),
                leaders.get(),
            )
            .await,
        )
    }

    async fn tournament_results(
        &self,
        id: TournamentId,
        nb: Option<ResultCount>,
    ) -> Result<Vec<TournamentStanding>> {
        let nb = nb.map_or(100, |nb| nb.get());
        tournaments::tournament_results(self.services.lichess(), id.as_str(), nb).await
    }

    async fn tournament_teams(&self, id: TournamentId) -> Result<Vec<TeamStanding>> {
        tournaments::tournament_teams(self.services.lichess(), id.as_str()).await
    }

    async fn created_tournaments(&self, username: Username) -> Result<Vec<TournamentSummary>> {
        tournaments::created_tournaments(self.services.lichess(), username.as_str()).await
    }

    async fn played_tournaments(&self, username: Username) -> Result<Vec<PlayedTournament>> {
        tournaments::played_tournaments(self.services.lichess(), username.as_str()).await
    }

    async fn create_swiss(
        &self,
        account: Username,
        team: TeamId,
        swiss: NewSwiss,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::create_swiss(lichess, account.as_str(), team.as_str(), &swiss).await
    }

    async fn update_swiss(
        &self,
        account: Username,
        id: TournamentId,
        swiss: NewSwiss,
    ) -> Result<Reply<TournamentSummary>> {
        let lichess = self.services.lichess();
        tournaments::update_swiss(lichess, account.as_str(), id.as_str(), &swiss).await
    }

    async fn schedule_swiss_round(
        &self,
        account: Username,
        id: TournamentId,
        date: RoundDate,
    ) -> Result<Reply<bool>> {
        let lichess = self.services.lichess();
        done(
            tournaments::schedule_swiss_round(lichess, account.as_str(), id.as_str(), date.get())
                .await,
        )
    }

    async fn swiss_trf(&self, id: TournamentId) -> Result<String> {
        tournaments::swiss_trf(self.services.lichess(), id.as_str()).await
    }

    async fn bulk_pairings(&self, account: Username) -> Result<Reply<Vec<BulkPairing>>> {
        self.services
            .lichess()
            .bulk_pairings(account.as_str())
            .await
    }

    async fn bulk_pairing(&self, account: Username, id: LichessId) -> Result<Reply<BulkPairing>> {
        self.services
            .lichess()
            .bulk_pairing(account.as_str(), id.as_str())
            .await
    }

    async fn create_bulk_pairing(
        &self,
        account: Username,
        pairing: NewBulkPairing,
    ) -> Result<Reply<BulkPairing>> {
        self.services
            .lichess()
            .create_bulk_pairing(account.as_str(), &pairing)
            .await
    }

    async fn cancel_bulk_pairing(&self, account: Username, id: LichessId) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .cancel_bulk_pairing(account.as_str(), id.as_str())
            .await
    }

    async fn start_bulk_pairing_clocks(
        &self,
        account: Username,
        id: LichessId,
    ) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .start_bulk_pairing_clocks(account.as_str(), id.as_str())
            .await
    }

    async fn bulk_pairing_games(
        &self,
        account: Username,
        id: LichessId,
        name: DatabaseName,
    ) -> Result<Reply<GameDbSaved>> {
        let pgn = done_or_reconnect!(
            self.services
                .lichess()
                .bulk_pairing_games(account.as_str(), id.as_str())
                .await?
        );
        if pgn.trim().is_empty() {
            return Err(kchess_contracts::error::CoreError::new(
                kchess_contracts::said::THIS_BULK_PAIRING_HAS_NO_GAMES_YET,
            ));
        }
        let saved = self
            .gamedb
            .add_games(crate::gamedb::edit::Into::New(name.into_string()), pgn)
            .await?;
        Ok(Reply::Done(saved))
    }

    async fn start_game_clocks(
        &self,
        game: GameId,
        white: Username,
        black: Username,
    ) -> Result<Reply<bool>> {
        self.services
            .lichess()
            .start_game_clocks(game.as_str(), white.as_str(), black.as_str())
            .await
    }
}
