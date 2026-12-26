use serde::de::IgnoredAny;
use tokio_util::sync::CancellationToken;

use super::arena::arena_detail;
use super::swiss::swiss_detail;
use super::system_path;
use crate::lichess::accounts::{Lichess, Reply, path_segment};
use crate::lichess::client::Lane;
use kchess_contracts::error::Result as CoreResult;
use kchess_contracts::types::{TournamentDetail, TournamentSystem, UsageKind};

pub async fn tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    page: u32,
) -> CoreResult<TournamentDetail> {
    Ok(tournament_signed(lichess, system, id, account, page)
        .await?
        .0)
}

pub async fn tournament_signed(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    page: u32,
) -> CoreResult<(TournamentDetail, bool)> {
    let auth = lichess.optional_login(account, UsageKind::Tournament).await;
    let detail = if system == TournamentSystem::Arena {
        arena_detail(lichess, id, page, &auth).await
    } else {
        swiss_detail(lichess, id, &auth).await
    }?;
    Ok((detail, auth.signed()))
}

pub async fn join_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    password: Option<&str>,
    team: Option<&str>,
) -> CoreResult<Reply<()>> {
    let arena = system == TournamentSystem::Arena;
    let team = team.filter(|team| !team.is_empty() && arena);
    let path = format!("/api/{}/{}/join", system_path(system), path_segment(id));
    let password = password.filter(|value| !value.is_empty());
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            let mut form: Vec<(&str, &str)> = Vec::new();
            if let Some(password) = password {
                form.push(("password", password));
            }
            if arena {
                form.push(("pairMeAsap", "true"));
            }
            if let Some(team) = team {
                form.push(("team", team));
            }
            lichess
                .client()
                .post(&path, &auth)
                .form(&form)
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

pub async fn leave_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
) -> CoreResult<Reply<()>> {
    act(lichess, system, id, account, "withdraw").await
}

pub async fn terminate_tournament(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
) -> CoreResult<Reply<()>> {
    act(lichess, system, id, account, "terminate").await
}

async fn act(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    account: &str,
    verb: &str,
) -> CoreResult<Reply<()>> {
    let path = format!("/api/{}/{}/{verb}", system_path(system), path_segment(id));
    lichess
        .as_account(account, UsageKind::Tournament, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
}

pub async fn tournament_games(
    lichess: &Lichess,
    system: TournamentSystem,
    id: &str,
    cancel: &CancellationToken,
    on_text: &mut (dyn FnMut(&str) -> CoreResult<()> + Send),
) -> CoreResult<()> {
    let path = format!("/api/{}/{}/games", system_path(system), path_segment(id));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Games))
        .query(&[("clocks", "true"), ("evals", "true"), ("opening", "true")])
        .accept("application/x-chess-pgn")
        .lane(Lane::Export)
        .cancel(cancel)
        .chunks(on_text)
        .await
}
