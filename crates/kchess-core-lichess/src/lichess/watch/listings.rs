use serde::Deserialize;
use serde_json::Value;

use super::{
    BroadcastRoundPlace, BroadcastRoundRef, BroadcastSummary, BroadcastTourDetail, TV_CHANNELS,
    TvChannel, WatchPlayer,
};
use crate::lichess::accounts::{Lichess, path_segment};
use crate::lichess::client::Lane;
use crate::lichess::decode::{Loose, Millis, Object, Text, read};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{
    BroadcastGroup, BroadcastInfo, BroadcastPage, BroadcastPlayer, BroadcastPlayerDetail,
    BroadcastPlayerGame, BroadcastSection, BroadcastTeam, ChatLine, ChatRoom, LiveGame,
    LiveStreamer, PlayerGame, Simul, UsageKind,
};
use kchess_domain::js;

pub fn broadcast_summaries(entries: &[Value], section: BroadcastSection) -> Vec<BroadcastSummary> {
    entries
        .iter()
        .take(30)
        .filter_map(|entry| {
            let ListingRaw { tour, round } = read(entry)?;
            let ongoing = round.as_ref().is_some_and(|round| round.ongoing);
            let upcoming = round.as_ref().is_some_and(|round| {
                !ongoing && !round.finished && round.finished_at.is_none_or(|at| at == 0.0)
            });
            let section = if ongoing {
                BroadcastSection::Active
            } else if upcoming {
                BroadcastSection::Upcoming
            } else {
                section
            };
            Some(BroadcastSummary {
                players: tour.info.and_then(|info| info.players).map(String::from),
                tour_id: tour.id.into(),
                tour_name: tour.name.into(),
                description: tour.description.map(String::from),
                image: tour
                    .image
                    .map(String::from)
                    .filter(|image| lichess_image(image)),
                round_id: round.as_ref().map(|round| round.id.0.clone()),
                round_name: round.as_ref().map(|round| round.name.0.clone()),
                ongoing: round.as_ref().is_some_and(|round| round.ongoing),
                starts_at: round
                    .as_ref()
                    .and_then(|round| round.starts_at)
                    .map(|at| at.0),
                section,
            })
        })
        .collect()
}

fn lichess_image(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| crate::lichess::pictures::on_lichess(&url))
}

#[derive(Deserialize)]
struct ListingRaw {
    tour: TourRaw,
    #[serde(default)]
    round: Option<RoundRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InfoRaw {
    #[serde(default)]
    players: Option<Text<500>>,
    #[serde(default)]
    format: Loose<Text<200>>,
    #[serde(default)]
    tc: Loose<Text<200>>,
    #[serde(default, rename = "fideTC")]
    fide_tc: Loose<Text<20>>,
    #[serde(default)]
    time_zone: Loose<Text<100>>,
    #[serde(default)]
    location: Loose<Text<200>>,
    #[serde(default)]
    website: Loose<Text<600>>,
    #[serde(default)]
    standings: Loose<Text<600>>,
    #[serde(default)]
    regulations: Loose<Text<600>>,
}

impl InfoRaw {
    fn info(self) -> BroadcastInfo {
        let text = |text: Loose<Text<600>>| text.0.map(String::from);
        BroadcastInfo {
            format: self.format.0.map(String::from),
            time_control: self.tc.0.map(String::from),
            fide_time_control: self.fide_tc.0.map(String::from),
            time_zone: self.time_zone.0.map(String::from),
            location: self.location.0.map(String::from),
            players: self.players.map(String::from),
            website: text(self.website),
            standings: text(self.standings),
            regulations: text(self.regulations),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TourRaw {
    id: Text<12>,
    name: Text<200>,
    #[serde(default)]
    description: Option<Text<20000>>,
    #[serde(default)]
    image: Option<Text<400>>,
    #[serde(default)]
    info: Option<InfoRaw>,
    #[serde(default, deserialize_with = "flag")]
    team_table: bool,
}

#[derive(Deserialize)]
struct GroupRaw {
    id: Text<12>,
    name: Text<200>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct RoundRaw {
    id: Text<12>,
    name: Text<120>,
    #[serde(default, deserialize_with = "flag")]
    ongoing: bool,
    #[serde(default, deserialize_with = "flag")]
    finished: bool,
    #[serde(default)]
    pub(super) finished_at: Option<f64>,
    #[serde(default)]
    starts_at: Option<Millis>,
}

fn flag<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
    Option::<bool>::deserialize(deserializer).map(Option::unwrap_or_default)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageRaw {
    #[serde(default)]
    current_page_results: Loose<Vec<Value>>,
}

#[derive(Default, Deserialize)]
struct TopRaw {
    #[serde(default)]
    active: Loose<Vec<Value>>,
    #[serde(default)]
    upcoming: Loose<Vec<Value>>,
    #[serde(default)]
    past: Loose<PageRaw>,
}

#[derive(Deserialize)]
struct RoundPlaceRaw {
    #[serde(default)]
    tour: Loose<TourIdRaw>,
}

#[derive(Deserialize)]
struct TourIdRaw {
    #[serde(default)]
    id: Loose<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TourDetailRaw {
    #[serde(default)]
    tour: Loose<TourRaw>,
    #[serde(default)]
    rounds: Loose<Vec<Loose<RoundRaw>>>,
    #[serde(default)]
    default_round_id: Loose<String>,
    #[serde(default)]
    group: Loose<GroupRaw>,
}

#[derive(Deserialize)]
struct ChannelUserRaw {
    #[serde(default)]
    name: Loose<String>,
    #[serde(default)]
    title: Loose<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChannelRaw {
    #[serde(default)]
    user: Loose<ChannelUserRaw>,
    #[serde(default)]
    rating: Loose<f64>,
    #[serde(default)]
    game_id: Loose<String>,
}

pub async fn tv_channels(lichess: &Lichess) -> CoreResult<Vec<TvChannel>> {
    let raw: Value = lichess
        .client()
        .get("/api/tv/channels", &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    Ok(TV_CHANNELS
        .iter()
        .map(|(key, label)| {
            let entry: Option<ChannelRaw> = raw.get(*key).and_then(read);
            let (user, rating, game_id) = entry.map_or((None, None, None), |entry| {
                (entry.user.0, entry.rating.0, entry.game_id.0)
            });
            let player = user.and_then(|user| {
                let name = user.name.0.filter(|name| !name.is_empty())?;
                Some(WatchPlayer {
                    name,
                    title: user.title.0,
                    rating,
                })
            });
            TvChannel {
                key: (*key).to_owned(),
                label: label.clone(),
                game_id,
                player,
            }
        })
        .collect())
}

pub async fn broadcasts(
    lichess: &Lichess,
    query: Option<&str>,
) -> CoreResult<Vec<BroadcastSummary>> {
    let query = query.map(js::trim).filter(|q| !q.is_empty());
    if let Some(query) = query {
        let raw: Loose<PageRaw> = lichess
            .client()
            .get(
                "/api/broadcast/search",
                &lichess.anonymous(UsageKind::Watch),
            )
            .query(&[("q", query.to_string()), ("page", "1".to_string())])
            .read_json()
            .await?;
        let entries = raw.0.unwrap_or_default().current_page_results.0;
        return Ok(broadcast_summaries(
            &entries.unwrap_or_default(),
            BroadcastSection::Past,
        ));
    }
    let raw: Loose<TopRaw> = lichess
        .client()
        .get("/api/broadcast/top", &lichess.anonymous(UsageKind::Watch))
        .query(&[("page", "1".to_string())])
        .read_json()
        .await?;
    let TopRaw {
        active,
        upcoming,
        past,
    } = raw.0.unwrap_or_default();
    let past = past.0.unwrap_or_default().current_page_results;
    let mut all = broadcast_summaries(&active.0.unwrap_or_default(), BroadcastSection::Active);
    all.extend(broadcast_summaries(
        &upcoming.0.unwrap_or_default(),
        BroadcastSection::Upcoming,
    ));
    all.extend(broadcast_summaries(
        &past.0.unwrap_or_default(),
        BroadcastSection::Past,
    ));
    Ok(all)
}

pub async fn broadcast_round(lichess: &Lichess, id: &str) -> CoreResult<BroadcastRoundPlace> {
    let path = format!("/api/broadcast/-/-/{}", path_segment(id));
    let raw: Loose<RoundPlaceRaw> = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    let tour = raw
        .0
        .and_then(|raw| raw.tour.0)
        .and_then(|tour| tour.id.0)
        .filter(|tour| !tour.is_empty())
        .ok_or_else(|| {
            CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_BROADCAST)
        })?;
    Ok(BroadcastRoundPlace {
        tour_id: tour,
        round_id: id.to_owned(),
    })
}

pub async fn broadcast_tour(lichess: &Lichess, id: &str) -> CoreResult<BroadcastTourDetail> {
    let path = format!("/api/broadcast/{}", path_segment(id));
    let raw: Loose<TourDetailRaw> = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    let unreadable =
        || CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_BROADCAST);
    tour_detail(raw.0.ok_or_else(unreadable)?)
}

pub(super) fn tour_detail(raw: TourDetailRaw) -> CoreResult<BroadcastTourDetail> {
    let TourDetailRaw {
        tour,
        rounds,
        default_round_id,
        group,
    } = raw;
    let tour = tour.0.ok_or_else(|| {
        CoreError::new(kchess_contracts::said::LICHESS_SENT_AN_UNREADABLE_BROADCAST)
    })?;
    let rounds = rounds
        .0
        .map(|rounds| {
            rounds
                .into_iter()
                .take(100)
                .filter_map(|round| round.0)
                .map(RoundRaw::round_ref)
                .collect()
        })
        .unwrap_or_default();
    Ok(BroadcastTourDetail {
        id: tour.id.into(),
        name: tour.name.into(),
        description: tour.description.map(String::from),
        rounds,
        default_round_id: default_round_id.0,
        info: tour.info.map(InfoRaw::info).unwrap_or_default(),
        team_table: tour.team_table,
        group: group.0.map(|group| BroadcastGroup {
            id: group.id.into(),
            name: group.name.into(),
        }),
    })
}

impl RoundRaw {
    pub(super) fn round_ref(self) -> BroadcastRoundRef {
        BroadcastRoundRef {
            id: self.id.into(),
            name: self.name.into(),
            ongoing: self.ongoing,
            finished: self.finished,
            starts_at: self.starts_at.map(|at| at.0),
        }
    }
}

const OFFICIAL: usize = 30;

fn shown_round(rounds: &[Value]) -> Option<Value> {
    let state = |round: &Value| read::<RoundRaw>(round);
    rounds
        .iter()
        .find(|round| state(round).is_some_and(|round| round.ongoing))
        .or_else(|| {
            rounds.iter().find(|round| {
                state(round).is_some_and(|round| {
                    !round.finished && round.finished_at.is_none_or(|at| at == 0.0)
                })
            })
        })
        .or_else(|| rounds.last())
        .cloned()
}

pub async fn official_broadcasts(lichess: &Lichess) -> CoreResult<Vec<BroadcastSummary>> {
    let entries = lichess
        .client()
        .get("/api/broadcast", &lichess.anonymous(UsageKind::Watch))
        .query(&[("nb", OFFICIAL.to_string())])
        .lane(Lane::List)
        .records("broadcast", OFFICIAL, |raw: Object<OfficialRaw>| {
            Some(official_entry(raw))
        })
        .await?;
    Ok(broadcast_summaries(&entries, BroadcastSection::Past))
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct OfficialRaw {
    tour: Option<Value>,
    rounds: Loose<Vec<Value>>,
}

fn official_entry(raw: Object<OfficialRaw>) -> Value {
    let raw = raw.0.unwrap_or_default();
    let rounds = raw.rounds.0.unwrap_or_default();
    let round = shown_round(&rounds).unwrap_or(Value::Null);
    serde_json::json!({ "tour": raw.tour, "round": round })
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreatorPageRaw {
    #[serde(default)]
    current_page: Loose<u32>,
    #[serde(default)]
    nb_pages: Loose<u32>,
    #[serde(default)]
    current_page_results: Loose<Vec<Value>>,
}

pub async fn user_broadcasts(
    lichess: &Lichess,
    username: &str,
    page: u64,
) -> CoreResult<BroadcastPage> {
    let path = format!("/api/broadcast/by/{}", path_segment(username));
    let raw: Loose<CreatorPageRaw> = lichess
        .as_any_account(Some(username), UsageKind::Watch, |auth| {
            let path = path.clone();
            async move {
                lichess
                    .client()
                    .get(&path, &auth)
                    .query(&[("page", page.to_string())])
                    .read_json()
                    .await
            }
        })
        .await?;
    let raw = raw.0.unwrap_or_default();
    let items = broadcast_summaries(
        &raw.current_page_results.0.unwrap_or_default(),
        BroadcastSection::Past,
    );
    let page = raw.current_page.0.unwrap_or(page as u32).max(1);
    Ok(BroadcastPage {
        items,
        page,
        pages: raw.nb_pages.0.unwrap_or(page).max(page),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayerRaw {
    name: Text<200>,
    #[serde(default)]
    title: Loose<Text<8>>,
    #[serde(default)]
    rating: Loose<i64>,
    #[serde(default)]
    fide_id: Loose<u64>,
    #[serde(default)]
    fed: Loose<Text<8>>,
    #[serde(default)]
    team: Loose<Text<200>>,
    #[serde(default)]
    score: Loose<f64>,
    #[serde(default)]
    played: Loose<u32>,
    #[serde(default)]
    rank: Loose<u32>,
}

impl PlayerRaw {
    fn player(self) -> BroadcastPlayer {
        let name = String::from(self.name);
        BroadcastPlayer {
            id: self
                .fide_id
                .0
                .filter(|id| *id > 0)
                .map_or_else(|| name.clone(), |id| id.to_string()),
            name,
            title: self.title.0.map(String::from),
            rating: self.rating.0,
            fide_id: self.fide_id.0.filter(|id| *id > 0),
            federation: self.fed.0.map(String::from),
            team: self.team.0.map(String::from),
            score: self.score.0,
            played: self.played.0,
            rank: self.rank.0,
        }
    }
}

const PLAYERS_KEPT: usize = 1000;

pub async fn broadcast_players(lichess: &Lichess, tour: &str) -> CoreResult<Vec<BroadcastPlayer>> {
    let path = format!("/broadcast/{}/players", path_segment(tour));
    let raw: Loose<Vec<Loose<PlayerRaw>>> = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .accept("application/json")
        .read_json()
        .await?;
    Ok(raw
        .0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|player| player.0)
        .take(PLAYERS_KEPT)
        .map(PlayerRaw::player)
        .collect())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayerGameRaw {
    round: Text<12>,
    id: Text<12>,
    opponent: PlayerRaw,
    color: Text<5>,
    #[serde(default)]
    points: Loose<Text<3>>,
    #[serde(default)]
    rating_diff: Loose<i64>,
    #[serde(default, deserialize_with = "flag")]
    ongoing: bool,
}

#[derive(Deserialize)]
struct PlayerDetailRaw {
    #[serde(flatten)]
    player: PlayerRaw,
    #[serde(default)]
    games: Loose<Vec<Loose<PlayerGameRaw>>>,
}

pub async fn broadcast_player_games(
    lichess: &Lichess,
    tour: &str,
    player: &str,
) -> CoreResult<BroadcastPlayerDetail> {
    let path = format!(
        "/broadcast/{}/players/{}",
        path_segment(tour),
        path_segment(player)
    );
    let raw: PlayerDetailRaw = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .accept("application/json")
        .read_json()
        .await?;
    let games = raw
        .games
        .0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|game| game.0)
        .take(200)
        .filter_map(|game| {
            Some(BroadcastPlayerGame {
                color: kchess_domain::color::from_name(&game.color)?,
                round_id: game.round.into(),
                game_id: game.id.into(),
                opponent: game.opponent.player(),
                points: game.points.0.map(String::from),
                rating_diff: game.rating_diff.0,
                ongoing: game.ongoing,
            })
        })
        .collect();
    Ok(BroadcastPlayerDetail {
        player: raw.player.player(),
        games,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TeamRaw {
    name: Text<200>,
    #[serde(default)]
    mp: Loose<f64>,
    #[serde(default)]
    gp: Loose<f64>,
    #[serde(default)]
    average_rating: Loose<i64>,
    #[serde(default)]
    matches: Loose<Vec<Value>>,
}

pub async fn broadcast_teams(lichess: &Lichess, tour: &str) -> CoreResult<Vec<BroadcastTeam>> {
    let path = format!("/broadcast/{}/teams/standings", path_segment(tour));
    let raw: Loose<Vec<Loose<TeamRaw>>> = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .accept("application/json")
        .read_json()
        .await?;
    Ok(raw
        .0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|team| team.0)
        .take(PLAYERS_KEPT)
        .map(|team| BroadcastTeam {
            name: team.name.into(),
            match_points: team.mp.0.unwrap_or_default(),
            game_points: team.gp.0.unwrap_or_default(),
            average_rating: team.average_rating.0,
            matches: team.matches.0.map_or(0, |matches| matches.len() as u32),
        })
        .collect())
}

const CHAT_KEPT: usize = 200;
const CHANNEL_GAMES: usize = 10;

#[derive(Deserialize)]
struct CurrentRaw {
    id: Text<12>,
    #[serde(default)]
    status: Loose<String>,
}

pub async fn current_game(lichess: &Lichess, username: &str) -> CoreResult<PlayerGame> {
    let path = format!("/api/user/{}/current-game", path_segment(username));
    let raw: CurrentRaw = lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .query(&[
            ("moves", "false"),
            ("tags", "false"),
            ("clocks", "false"),
            ("evals", "false"),
            ("opening", "false"),
        ])
        .accept("application/json")
        .read_json()
        .await?;
    let status = raw.status.0.unwrap_or_default();
    Ok(PlayerGame {
        game_id: raw.id.into(),
        ongoing: matches!(status.as_str(), "created" | "started"),
    })
}

#[derive(Deserialize)]
struct ChatRaw {
    #[serde(default)]
    lines: Loose<Vec<Loose<ChatLineRaw>>>,
}

#[derive(Deserialize)]
struct ChatLineRaw {
    user: String,
    text: String,
}

pub async fn game_chat(lichess: &Lichess, id: &str) -> CoreResult<Vec<ChatLine>> {
    game_chat_in(lichess, id, Lane::Background).await
}

pub(crate) async fn game_chat_in(
    lichess: &Lichess,
    id: &str,
    lane: Lane,
) -> CoreResult<Vec<ChatLine>> {
    let path = format!("/api/game/{}/chat", path_segment(id));
    let raw: ChatRaw = match lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .lane(lane)
        .read_json()
        .await
    {
        Err(cause) if cause.kind == Some(ErrorKind::NotFound) => return Ok(Vec::new()),
        read => read?,
    };
    let lines: Vec<ChatLineRaw> = raw
        .lines
        .0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|line| line.0)
        .collect();
    let start = lines.len().saturating_sub(CHAT_KEPT);
    Ok(lines
        .into_iter()
        .skip(start)
        .map(|line| ChatLine {
            user: js::slice_utf16(&line.user, 40).to_string(),
            text: js::slice_utf16(&line.text, 400).to_string(),
            room: ChatRoom::Spectator,
        })
        .collect())
}

pub async fn tv_channel_games(lichess: &Lichess, channel: &str) -> CoreResult<Vec<LiveGame>> {
    let path = format!("/api/tv/{}", path_segment(channel));
    lichess
        .client()
        .get(&path, &lichess.anonymous(UsageKind::Watch))
        .query(&[
            ("nb", CHANNEL_GAMES.to_string()),
            ("moves", "true".to_string()),
            ("tags", "false".to_string()),
            ("clocks", "false".to_string()),
            ("opening", "false".to_string()),
        ])
        .lane(Lane::List)
        .records("game", CHANNEL_GAMES, |raw: Value| {
            super::feed::live_game(&raw)
        })
        .await
}

#[derive(Default, Deserialize)]
struct StreamRaw {
    #[serde(default)]
    status: Loose<Text<400>>,
}

#[derive(Default, Deserialize)]
struct StreamerRaw {
    #[serde(default)]
    headline: Loose<Text<400>>,
}

#[derive(Deserialize)]
struct LiveStreamerRaw {
    name: Text<40>,
    #[serde(default)]
    title: Loose<Text<8>>,
    #[serde(default)]
    stream: Loose<StreamRaw>,
    #[serde(default)]
    streamer: Loose<StreamerRaw>,
}

pub async fn live_streamers(lichess: &Lichess) -> CoreResult<Vec<LiveStreamer>> {
    let raw: Loose<Vec<Loose<LiveStreamerRaw>>> = lichess
        .client()
        .get("/api/streamer/live", &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    Ok(raw
        .0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| entry.0)
        .take(100)
        .map(|entry| LiveStreamer {
            name: entry.name.into(),
            title: entry.title.0.map(String::from),
            status: entry
                .stream
                .0
                .and_then(|stream| stream.status.0)
                .map(String::from),
            headline: entry
                .streamer
                .0
                .and_then(|streamer| streamer.headline.0)
                .map(String::from),
        })
        .collect())
}

#[derive(Deserialize)]
struct SimulHostRaw {
    name: Text<40>,
    #[serde(default)]
    title: Loose<Text<8>>,
    #[serde(default)]
    rating: Loose<i64>,
    #[serde(default, rename = "gameId")]
    game_id: Loose<Text<12>>,
}

#[derive(Deserialize)]
struct SimulVariantRaw {
    name: Text<40>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SimulRaw {
    id: Text<12>,
    host: SimulHostRaw,
    full_name: Text<200>,
    #[serde(default)]
    variants: Loose<Vec<Loose<SimulVariantRaw>>>,
    #[serde(default)]
    nb_applicants: Loose<i64>,
    #[serde(default)]
    nb_pairings: Loose<i64>,
    #[serde(default)]
    estimated_start_at: Loose<Millis>,
}

#[derive(Default, Deserialize)]
struct SimulsRaw {
    #[serde(default)]
    started: Loose<Vec<Loose<SimulRaw>>>,
    #[serde(default)]
    created: Loose<Vec<Loose<SimulRaw>>>,
}

fn simuls_of(list: Loose<Vec<Loose<SimulRaw>>>, running: bool) -> impl Iterator<Item = Simul> {
    list.0
        .unwrap_or_default()
        .into_iter()
        .filter_map(|entry| entry.0)
        .map(move |raw| Simul {
            id: raw.id.into(),
            name: raw.full_name.into(),
            host: raw.host.name.into(),
            host_title: raw.host.title.0.map(String::from),
            host_rating: raw.host.rating.0,
            host_game: raw.host.game_id.0.map(String::from).filter(|_| running),
            variants: raw
                .variants
                .0
                .unwrap_or_default()
                .into_iter()
                .filter_map(|variant| variant.0.map(|variant| variant.name.into()))
                .collect(),
            running,
            applicants: raw.nb_applicants.0.unwrap_or_default(),
            pairings: raw.nb_pairings.0.unwrap_or_default(),
            starts_at: raw.estimated_start_at.0.map(|at| at.0),
        })
}

pub async fn current_simuls(lichess: &Lichess) -> CoreResult<Vec<Simul>> {
    let raw: Loose<SimulsRaw> = lichess
        .client()
        .get("/api/simul", &lichess.anonymous(UsageKind::Watch))
        .read_json()
        .await?;
    let raw = raw.0.unwrap_or_default();
    Ok(simuls_of(raw.started, true)
        .chain(simuls_of(raw.created, false))
        .take(100)
        .collect())
}
