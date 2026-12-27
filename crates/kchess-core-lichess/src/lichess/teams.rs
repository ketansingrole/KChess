use serde::Deserialize;
use serde::de::IgnoredAny;

use super::accounts::{Lichess, Reply, path_segment};
use super::client::{Auth, Lane};
use super::decode::{List, Loose, Millis, Text, each};
use super::settle::settle;
use super::tournaments::{team_arenas, team_swiss};
use kchess_contracts::error::{CoreError, Result as CoreResult};
use kchess_contracts::types::{
    LichessTeam, TeamJoinRequest, TeamList, TeamMember, TeamUpdate, TeamUpdatePage,
    TournamentSummary, TournamentTeam, UsageKind,
};

pub(crate) const TEAM_MEMBERS: usize = 5000;

#[derive(Deserialize)]
struct RawLightUser {
    name: Text<40>,
}

#[derive(Deserialize)]
struct RawLightTeam {
    id: Text<60>,
    name: Text<120>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawTeam {
    id: Text<60>,
    name: Text<120>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    leader: Loose<RawLightUser>,
    #[serde(default)]
    leaders: List<RawLightUser>,
    #[serde(default)]
    nb_members: Option<u64>,
    #[serde(default)]
    open: Option<bool>,
    #[serde(default)]
    joined: Option<bool>,
    #[serde(default)]
    requested: Option<bool>,
}

impl RawTeam {
    fn read(self, signed: bool) -> LichessTeam {
        let mut leaders: Vec<String> = each(&self.leaders)
            .map(|leader| leader.name.0.clone())
            .collect();
        if let Some(first) = self.leader.0
            && !leaders
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&first.name))
        {
            leaders.insert(0, first.name.0);
        }
        LichessTeam {
            id: self.id.0,
            name: self.name.0,
            description: self.description.filter(|text| !text.trim().is_empty()),
            leaders,
            nb_members: self.nb_members.unwrap_or(0),
            open: self.open.unwrap_or(false),
            joined: signed.then(|| self.joined.unwrap_or(false)),
            requested: signed.then(|| self.requested.unwrap_or(false)),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", bound = "T: serde::de::DeserializeOwned")]
struct RawPager<T> {
    current_page: u32,
    current_page_results: List<T>,
    nb_results: u64,
    nb_pages: u32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawMember {
    name: Text<40>,
    #[serde(default)]
    title: Option<Text<8>>,
    #[serde(default)]
    joined_team_at: Option<Millis>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawRequest {
    user_id: Text<40>,
    date: Millis,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize)]
struct RawRequestUser {
    username: Text<40>,
}

#[derive(Deserialize)]
struct RawRequestWithUser {
    request: RawRequest,
    #[serde(default)]
    user: Loose<RawRequestUser>,
}

#[derive(Deserialize)]
struct RawMessage {
    id: Text<20>,
    date: Millis,
    sender: RawLightUser,
    #[serde(default)]
    team: Loose<RawLightTeam>,
    text: String,
}

#[derive(Deserialize)]
struct RawUpdate {
    msg: RawMessage,
    seen: bool,
}

#[derive(Deserialize)]
struct RawUpdates {
    updates: RawPager<RawUpdate>,
}

pub async fn teams_of(
    lichess: &Lichess,
    username: &str,
    kind: UsageKind,
) -> CoreResult<Vec<LichessTeam>> {
    let path = format!("/api/team/of/{}", path_segment(username));
    let teams: Loose<Vec<Loose<RawTeam>>> = lichess
        .as_owner(username, kind, |auth| {
            let path = &path;
            async move { lichess.client().get(path, &auth).read_json().await }
        })
        .await?;
    let teams = teams.0.ok_or_else(|| {
        CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_TEAM_LIST)
    })?;
    Ok(teams
        .into_iter()
        .filter_map(|team| Some(team.0?.read(false)))
        .collect())
}

pub async fn search_teams(lichess: &Lichess, text: &str, page: u32) -> CoreResult<TeamList> {
    let auth = lichess.anonymous(UsageKind::Profile);
    let page = page.max(1).to_string();
    let request = if text.is_empty() {
        lichess
            .client()
            .get("/api/team/all", &auth)
            .query(&[("page", page.as_str())])
    } else {
        lichess
            .client()
            .get("/api/team/search", &auth)
            .query(&[("text", text), ("page", page.as_str())])
    };
    let raw: RawPager<RawTeam> = request.read_json().await?;
    Ok(TeamList {
        teams: raw
            .current_page_results
            .0
            .into_iter()
            .flatten()
            .filter_map(|team| Some(team.0?.read(false)))
            .collect(),
        page: raw.current_page,
        pages: raw.nb_pages,
        total: raw.nb_results,
    })
}

pub async fn team(lichess: &Lichess, id: &str, account: &str) -> CoreResult<LichessTeam> {
    let auth = lichess.optional_login(account, UsageKind::Profile).await;
    let signed = auth.signed();
    let raw: RawTeam = lichess
        .client()
        .get(&format!("/api/team/{}", path_segment(id)), &auth)
        .read_json()
        .await?;
    Ok(raw.read(signed))
}

pub async fn team_tournaments(lichess: &Lichess, id: &str) -> CoreResult<Vec<TournamentSummary>> {
    let mut events = team_arenas(lichess, "", id, None).await?;
    events.extend(team_swiss(lichess, "", id, None).await?);
    events.sort_by_key(|event| std::cmp::Reverse(event.starts_at));
    Ok(events)
}

pub async fn team_members(
    lichess: &Lichess,
    id: &str,
    account: &str,
) -> CoreResult<Vec<TeamMember>> {
    let auth = lichess.optional_login(account, UsageKind::Profile).await;
    lichess
        .client()
        .get(&format!("/api/team/{}/users", path_segment(id)), &auth)
        .lane(Lane::Export)
        .records("member", TEAM_MEMBERS, |raw: Loose<RawMember>| {
            let raw = raw.0?;
            Some(TeamMember {
                name: raw.name.0,
                title: raw.title.map(|title| title.0),
                joined_at: raw.joined_team_at.map(|at| at.0),
            })
        })
        .await
}

pub async fn join_team(
    lichess: &Lichess,
    account: &str,
    id: &str,
    message: Option<&str>,
    password: Option<&str>,
) -> CoreResult<Reply<bool>> {
    let mut form: Vec<(&str, &str)> = Vec::new();
    if let Some(message) = message {
        form.push(("message", message));
    }
    if let Some(password) = password.filter(|password| !password.is_empty()) {
        form.push(("password", password));
    }
    write(
        lichess,
        account,
        format!("/team/{}/join", path_segment(id)),
        &form,
        Lane::Asked,
    )
    .await
}

pub async fn leave_team(lichess: &Lichess, account: &str, id: &str) -> CoreResult<Reply<bool>> {
    write(
        lichess,
        account,
        format!("/team/{}/quit", path_segment(id)),
        &[],
        Lane::Background,
    )
    .await
}

pub async fn team_updates(
    lichess: &Lichess,
    account: &str,
    team: Option<&str>,
    page: u32,
) -> CoreResult<Reply<TeamUpdatePage>> {
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            updates_page(lichess, &auth, team, page).await
        })
        .await
}

async fn updates_page(
    lichess: &Lichess,
    auth: &Auth,
    team: Option<&str>,
    page: u32,
) -> CoreResult<TeamUpdatePage> {
    let path = match team {
        Some(team) => format!("/team/updates/{}", path_segment(team)),
        None => "/team/updates".to_string(),
    };
    let page = page.max(1).to_string();
    let raw: RawUpdates = lichess
        .client()
        .get(&path, auth)
        .query(&[("page", page.as_str())])
        .read_json()
        .await?;
    Ok(TeamUpdatePage {
        updates: raw
            .updates
            .current_page_results
            .0
            .into_iter()
            .flatten()
            .filter_map(|update| {
                let RawUpdate { msg, seen } = update.0?;
                Some(TeamUpdate {
                    id: msg.id.0,
                    team: msg.team.0.map(|team| TournamentTeam {
                        id: team.id.0,
                        name: team.name.0,
                    }),
                    sender: msg.sender.name.0,
                    text: msg.text,
                    date: msg.date.0,
                    seen,
                })
            })
            .collect(),
        page: raw.updates.current_page,
        pages: raw.updates.nb_pages,
    })
}

pub async fn team_requests(
    lichess: &Lichess,
    account: &str,
    id: &str,
) -> CoreResult<Reply<Vec<TeamJoinRequest>>> {
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            requests(lichess, &auth, id).await
        })
        .await
}

async fn requests(lichess: &Lichess, auth: &Auth, id: &str) -> CoreResult<Vec<TeamJoinRequest>> {
    let path = format!("/api/team/{}/requests", path_segment(id));
    let raw: Vec<Loose<RawRequestWithUser>> = lichess.client().get(&path, auth).read_json().await?;
    Ok(raw
        .into_iter()
        .filter_map(|entry| {
            let RawRequestWithUser { request, user } = entry.0?;
            Some(TeamJoinRequest {
                name: user.0.map_or(request.user_id.0, |user| user.username.0),
                message: request.message.filter(|text| !text.trim().is_empty()),
                date: request.date.0,
            })
        })
        .collect())
}

pub async fn answer_team_request(
    lichess: &Lichess,
    account: &str,
    id: &str,
    username: &str,
    accept: bool,
) -> CoreResult<Reply<bool>> {
    let path = format!(
        "/api/team/{}/request/{}/{}",
        path_segment(id),
        path_segment(username),
        if accept { "accept" } else { "decline" }
    );
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            let sent = lichess
                .client()
                .post(&path, &auth)
                .read_json::<IgnoredAny>()
                .await;
            match sent {
                Ok(_) => Ok(true),
                Err(cause) if cause.may_have_been_done() => {
                    let unsure =
                        kchess_contracts::said::LICHESS_MAY_HAVE_ANSWERED_THIS_REQUEST_CHECK;
                    settle(cause, unsure, || async {
                        let waiting = requests(lichess, &auth, id).await?;
                        let answered = !waiting
                            .iter()
                            .any(|request| request.name.eq_ignore_ascii_case(username));
                        Ok(answered.then_some(true))
                    })
                    .await
                }
                Err(cause) => Err(cause),
            }
        })
        .await
}

pub async fn kick_team_member(
    lichess: &Lichess,
    account: &str,
    id: &str,
    username: &str,
) -> CoreResult<Reply<bool>> {
    let path = format!(
        "/api/team/{}/kick/{}",
        path_segment(id),
        path_segment(username)
    );
    write(lichess, account, path, &[], Lane::Background).await
}

const CLOCK_SKEW_MS: i64 = 5 * 60_000;

pub async fn message_team(
    lichess: &Lichess,
    account: &str,
    id: &str,
    text: &str,
) -> CoreResult<Reply<bool>> {
    let path = format!("/team/{}/pm-all", path_segment(id));
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            let sent_at = crate::time::now_ms();
            let sent = lichess
                .client()
                .post(&path, &auth)
                .form(&[("message", text)])
                .read_json::<IgnoredAny>()
                .await;
            match sent {
                Ok(_) => Ok(true),
                Err(cause) if cause.may_have_been_done() => {
                    let kept = with_lichess_line_ends(text);
                    let unsure = kchess_contracts::said::LICHESS_MAY_HAVE_SENT_THIS_MESSAGE_CHECK;
                    settle(cause, unsure, || async {
                        let latest = updates_page(lichess, &auth, Some(id), 1).await?;
                        let found = latest.updates.iter().any(|update| {
                            update.sender.eq_ignore_ascii_case(account)
                                && update.text.trim() == kept.trim()
                                && update.date >= sent_at - CLOCK_SKEW_MS
                        });
                        Ok(found.then_some(true))
                    })
                    .await
                }
                Err(cause) => Err(cause),
            }
        })
        .await
}

fn with_lichess_line_ends(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

async fn write(
    lichess: &Lichess,
    account: &str,
    path: String,
    form: &[(&str, &str)],
    lane: Lane,
) -> CoreResult<Reply<bool>> {
    lichess
        .as_account(account, UsageKind::Profile, |auth| async move {
            lichess
                .client()
                .post(&path, &auth)
                .form(form)
                .lane(lane)
                .read_json::<IgnoredAny>()
                .await
                .map(|_| true)
        })
        .await
}
