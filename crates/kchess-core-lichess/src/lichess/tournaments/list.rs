use super::arena::arena_summary;
use super::swiss::swiss_read;
use super::{RawArena, RawArenaList, RawPlayed, RawSwiss};
use crate::host::Level;
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::decode::Loose;
use crate::lichess::teams::teams_of;
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::said::{self, Said};
use kchess_contracts::types::{
    PlayedTournament, TournamentList, TournamentStatus, TournamentSummary, TournamentTeam,
    UsageKind,
};

fn team_problem(cause: &CoreError) -> &'static str {
    match cause.kind {
        Some(ErrorKind::Login) => "login",
        Some(ErrorKind::RateLimited) => "rate",
        _ => "other",
    }
}

async fn public_arenas(lichess: &Lichess, account: &str) -> CoreResult<Vec<TournamentSummary>> {
    let raw: Loose<RawArenaList> = lichess
        .client()
        .get(
            "/api/tournament",
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .read_json()
        .await?;
    let RawArenaList {
        started,
        created,
        finished,
    } = raw.0.unwrap_or_default();
    Ok([started, created, finished]
        .into_iter()
        .flat_map(|list| list.0.into_iter().flatten())
        .filter_map(|entry| entry.0.map(arena_summary))
        .collect())
}

pub async fn tournaments(lichess: &Lichess, account: &str) -> CoreResult<TournamentList> {
    let kept = lichess.take_public_arenas().filter(|_| !account.is_empty());
    let mut arenas = match kept {
        Some(arenas) => arenas,
        None => public_arenas(lichess, account).await?,
    };
    if account.is_empty() {
        lichess.keep_public_arenas(arenas.clone());
    }
    let mut events = TeamEvents::default();
    let teams = if account.is_empty() {
        Ok(())
    } else {
        team_events(lichess, account, &mut events).await
    };
    let TeamEvents {
        arenas: team_arenas,
        mut swiss,
        led_teams,
        mut problems,
    } = events;
    arenas.retain(|arena| !team_arenas.iter().any(|team| team.id == arena.id));
    arenas.extend(team_arenas);
    if let Err(cause) = teams {
        lichess.host().log(
            Level::Warn,
            "tournaments",
            &format!("Could not load teams: {account} {}", cause.message),
        );
        problems.push(said::could_not_load_the_teams_of(
            account,
            team_problem(&cause),
        ));
    }
    arenas.sort_by_key(|tournament| tournament.starts_at);
    swiss.sort_by_key(|tournament| tournament.starts_at);
    Ok(TournamentList {
        arenas,
        swiss,
        problems,
        led_teams,
    })
}

#[derive(Default)]
struct TeamEvents {
    arenas: Vec<TournamentSummary>,
    swiss: Vec<TournamentSummary>,
    led_teams: Vec<TournamentTeam>,
    problems: Vec<Said>,
}

const TIMELINE_TEAMS: usize = 8;

async fn team_events(lichess: &Lichess, account: &str, events: &mut TeamEvents) -> CoreResult<()> {
    let teams = teams_of(lichess, account, UsageKind::Tournament).await?;
    for raw_team in teams.into_iter().take(TIMELINE_TEAMS) {
        let leads = raw_team
            .leaders
            .iter()
            .any(|leader| leader.eq_ignore_ascii_case(account));
        let team = TournamentTeam {
            id: raw_team.id,
            name: raw_team.name,
        };
        if leads {
            events.led_teams.push(team.clone());
        }
        let upcoming = |summary: &TournamentSummary| summary.status != TournamentStatus::Finished;
        let outcome = team_swiss(lichess, account, &team.id, Some(&team)).await;
        let team_already_named = outcome.is_err();
        match outcome {
            Ok(summaries) => events.swiss.extend(summaries.into_iter().filter(upcoming)),
            Err(cause) => {
                lichess.host().log(
                    Level::Warn,
                    "tournaments",
                    &format!("Could not load Swiss events: {} {}", team.id, cause.message),
                );
                events.problems.push(said::could_not_load_swiss_events_of(
                    &team.name,
                    team_problem(&cause),
                ));
            }
        }
        let outcome = team_arenas(lichess, account, &team.id, Some(&team)).await;
        match outcome {
            Ok(summaries) => events.arenas.extend(summaries.into_iter().filter(upcoming)),
            Err(cause) => {
                lichess.host().log(
                    Level::Warn,
                    "tournaments",
                    &format!("Could not load team arenas: {} {}", team.id, cause.message),
                );
                if team_already_named {
                    continue;
                }
                events.problems.push(said::could_not_load_arenas_of(
                    &team.name,
                    team_problem(&cause),
                ));
            }
        }
    }
    Ok(())
}

const TEAM_EVENTS: &str = "10";

pub(crate) async fn team_swiss(
    lichess: &Lichess,
    account: &str,
    id: &str,
    team: Option<&TournamentTeam>,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/team/{}/swiss", path_segment(id));
    lichess
        .client()
        .get(
            &path,
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .query(&[("max", TEAM_EVENTS)])
        .records("tournament", usize::MAX, |raw: Loose<RawSwiss>| {
            Some(swiss_read(raw.0?, team.cloned()).0)
        })
        .await
}

pub(crate) async fn team_arenas(
    lichess: &Lichess,
    account: &str,
    id: &str,
    team: Option<&TournamentTeam>,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/team/{}/arena", path_segment(id));
    lichess
        .client()
        .get(
            &path,
            &lichess.client().counted(account, UsageKind::Tournament),
        )
        .query(&[("max", TEAM_EVENTS)])
        .records("tournament", usize::MAX, |raw: Loose<RawArena>| {
            let mut summary = arena_summary(raw.0?);
            summary.team = team.cloned();
            Some(summary)
        })
        .await
}

const PLAYER_ARENAS: usize = 30;

pub async fn created_tournaments(
    lichess: &Lichess,
    username: &str,
) -> CoreResult<Vec<TournamentSummary>> {
    let path = format!("/api/user/{}/tournament/created", path_segment(username));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[("nb", PLAYER_ARENAS.to_string())])
        .lane(Lane::Export)
        .records("tournament", PLAYER_ARENAS, |raw: Loose<RawArena>| {
            raw.0.map(arena_summary)
        })
        .await
}

pub async fn played_tournaments(
    lichess: &Lichess,
    username: &str,
) -> CoreResult<Vec<PlayedTournament>> {
    let path = format!("/api/user/{}/tournament/played", path_segment(username));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Tournament))
        .query(&[
            ("nb", PLAYER_ARENAS.to_string()),
            ("performance", "true".to_string()),
        ])
        .lane(Lane::Export)
        .records("tournament", PLAYER_ARENAS, |raw: Loose<RawPlayed>| {
            let raw = raw.0?;
            Some(PlayedTournament {
                tournament: arena_summary(raw.tournament),
                rank: raw.player.rank,
                score: raw.player.score,
                games: raw.player.games,
                performance: raw.player.performance,
            })
        })
        .await
}
