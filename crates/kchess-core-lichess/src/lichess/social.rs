use std::collections::HashMap;

use kchess_contracts::said::{self, Said};

use serde::Deserialize;
use serde::de::IgnoredAny;
use serde_json::Value;

use super::accounts::{
    GameJson, Lichess, Reply, no_such_user, normalize_game, path_segment, profile_key,
};
use super::client::Lane;
use super::decode::{List, Loose, each, read};
use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_contracts::types::{
    ActivityDay, ActivityItem, ActivityKind, ImportedGame, Keyed, LeaderboardEntry, LichessGame,
    LichessRelation, LichessUser, PlayerNote, PlayerSuggestion, RatingChange, RelationAction,
    TimelineEntry, TopList, UploadedGame, UsageKind,
};
use kchess_domain::perf::Perf;
use kchess_domain::records::ratings::perf_label;
use kchess_domain::result::GameResult;

const USERS_PER_REQUEST: usize = 300;
const LEADERBOARD_SIZE: usize = 100;
const SEARCH_MIN: usize = 3;
const TIMELINE_SIZE: usize = 30;
const TIMELINE_PLAYERS: usize = 15;
const BOOKMARKS_MAX: usize = 100;
const IMPORTS_MAX: usize = 100;

fn count(value: &Loose<u64>) -> u64 {
    value.0.unwrap_or(0)
}

fn text(value: &Loose<String>) -> Option<String> {
    value.0.clone().filter(|text| !text.is_empty())
}

#[derive(Default, Deserialize)]
struct RelationRaw {
    #[serde(default)]
    following: Loose<bool>,
    #[serde(default)]
    blocking: Loose<bool>,
}

#[derive(Deserialize)]
struct ImportRaw {
    id: String,
    url: String,
}

#[derive(Default, Deserialize)]
struct LeaderboardRaw {
    #[serde(default)]
    users: List<LeaderRaw>,
}

#[derive(Deserialize)]
struct LeaderRaw {
    #[serde(default)]
    username: Loose<String>,
    #[serde(default)]
    title: Loose<String>,
    #[serde(default)]
    online: Loose<bool>,
    #[serde(default)]
    perfs: Loose<HashMap<String, Loose<PerfRaw>>>,
}

#[derive(Deserialize)]
struct PerfRaw {
    #[serde(default)]
    rating: Loose<f64>,
    #[serde(default)]
    progress: Loose<f64>,
}

#[derive(Deserialize)]
struct NoteRaw {
    #[serde(default)]
    text: Loose<String>,
    #[serde(default)]
    date: Loose<i64>,
}

#[derive(Default, Deserialize)]
struct SuggestionsRaw {
    #[serde(default)]
    result: List<SuggestionRaw>,
}

#[derive(Deserialize)]
struct SuggestionRaw {
    #[serde(default)]
    name: Loose<String>,
    #[serde(default)]
    id: Loose<String>,
    #[serde(default)]
    title: Loose<String>,
    #[serde(default)]
    online: Loose<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DayRaw {
    #[serde(default)]
    interval: Loose<IntervalRaw>,
    #[serde(default)]
    games: Loose<Keyed<Loose<ScoreRaw>>>,
    #[serde(default)]
    puzzles: Loose<PuzzlesRaw>,
    #[serde(default)]
    storm: Loose<RunsRaw>,
    #[serde(default)]
    racer: Loose<RunsRaw>,
    #[serde(default)]
    streak: Loose<RunsRaw>,
    #[serde(default)]
    tournaments: Loose<TournamentsRaw>,
    #[serde(default)]
    correspondence_moves: Loose<MovesRaw>,
    #[serde(default)]
    correspondence_ends: Loose<Keyed<Loose<EndedRaw>>>,
    #[serde(default)]
    follows: Loose<FollowsRaw>,
    #[serde(default)]
    studies: List<NamedRaw>,
    #[serde(default)]
    teams: List<NamedRaw>,
    #[serde(default)]
    posts: List<TopicRaw>,
    #[serde(default)]
    simuls: List<NamedRaw>,
    #[serde(default)]
    practice: List<NamedRaw>,
    #[serde(default)]
    patron: Loose<PatronRaw>,
    #[serde(default)]
    stream: Loose<bool>,
}

#[derive(Deserialize)]
struct IntervalRaw {
    #[serde(default)]
    start: Loose<f64>,
}

#[derive(Deserialize)]
struct ScoreRaw {
    #[serde(default)]
    win: Loose<u64>,
    #[serde(default)]
    loss: Loose<u64>,
    #[serde(default)]
    draw: Loose<u64>,
    #[serde(default)]
    rp: Loose<RatingRaw>,
}

#[derive(Deserialize)]
struct RatingRaw {
    before: f64,
    after: f64,
}

#[derive(Deserialize)]
struct PuzzlesRaw {
    #[serde(default)]
    score: Loose<ScoreRaw>,
}

#[derive(Deserialize)]
struct RunsRaw {
    #[serde(default)]
    runs: Loose<u64>,
    #[serde(default)]
    score: Loose<u64>,
}

#[derive(Deserialize)]
struct TournamentsRaw {
    #[serde(default)]
    best: List<BestRaw>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BestRaw {
    #[serde(default)]
    tournament: Loose<NamedRaw>,
    #[serde(default)]
    rank: Loose<u64>,
    #[serde(default)]
    rank_percent: Loose<u64>,
    #[serde(default)]
    nb_games: Loose<u64>,
}

#[derive(Deserialize)]
struct MovesRaw {
    #[serde(default)]
    nb: Loose<u64>,
    #[serde(default)]
    games: Loose<Vec<IgnoredAny>>,
}

#[derive(Deserialize)]
struct EndedRaw {
    #[serde(default)]
    score: Loose<ScoreRaw>,
}

#[derive(Deserialize)]
struct FollowsRaw {
    #[serde(default, rename = "in")]
    followers: Loose<FollowedRaw>,
    #[serde(default, rename = "out")]
    followed: Loose<FollowedRaw>,
}

#[derive(Deserialize)]
struct FollowedRaw {
    #[serde(default)]
    nb: Loose<u64>,
    #[serde(default)]
    ids: List<String>,
}

#[derive(Deserialize)]
struct NamedRaw {
    #[serde(default)]
    name: Loose<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TopicRaw {
    #[serde(default)]
    topic_name: Loose<String>,
}

#[derive(Deserialize)]
struct PatronRaw {
    #[serde(default)]
    months: Loose<u64>,
}

impl Lichess {
    pub async fn relation(
        &self,
        account: &str,
        username: &str,
    ) -> CoreResult<Reply<LichessRelation>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            let user: Loose<RelationRaw> = self
                .client()
                .get(&format!("/api/user/{}", path_segment(username)), &auth)
                .read_json()
                .await
                .map_err(|failure| no_such_user(username, failure))?;
            let user = user.0.unwrap_or_default();
            Ok(LichessRelation {
                following: user.following.0.unwrap_or(false),
                blocking: user.blocking.0.unwrap_or(false),
            })
        })
        .await
    }

    pub async fn set_relation(
        &self,
        account: &str,
        username: &str,
        action: RelationAction,
    ) -> CoreResult<Reply<()>> {
        let action = action.as_str();
        self.as_account(account, UsageKind::Profile, |auth| async move {
            self.client()
                .post(
                    &format!("/api/rel/{action}/{}", path_segment(username)),
                    &auth,
                )
                .form::<&str, &str>(&[])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
        })
        .await
    }

    pub async fn profiles(&self, usernames: &[String]) -> CoreResult<Vec<LichessUser>> {
        let mut users = Vec::new();
        for chunk in usernames.chunks(USERS_PER_REQUEST) {
            let page: Vec<LichessUser> = self
                .client()
                .post("/api/users", &self.anonymous(UsageKind::Profile))
                .text(chunk.join(","))
                .read_json()
                .await?;
            users.extend(page);
        }
        Ok(users)
    }

    pub async fn leaderboard(&self, perf: Perf) -> CoreResult<Vec<LeaderboardEntry>> {
        let perf = perf.key();
        if perf == "correspondence" {
            return Err(CoreError::new(
                kchess_contracts::said::LICHESS_HAS_NO_CORRESPONDENCE_LEADERBOARD,
            ));
        }
        let text = self
            .client()
            .get(
                &format!("/api/player/top/{LEADERBOARD_SIZE}/{}", path_segment(perf)),
                &self.anonymous(UsageKind::Profile),
            )
            .accept("application/vnd.lichess.v3+json")
            .read_text(None)
            .await?;
        let body: Loose<LeaderboardRaw> = serde_json::from_str(&text).map_err(|_| {
            CoreError::new(kchess_contracts::said::LICHESS_RETURNED_AN_INVALID_LEADERBOARD)
        })?;
        Ok(read_leaderboard(&body.0.unwrap_or_default(), perf))
    }

    pub async fn top_players(&self) -> CoreResult<Vec<TopList>> {
        let body: Loose<Keyed<List<LeaderRaw>>> = self
            .client()
            .get("/api/player", &self.anonymous(UsageKind::Profile))
            .read_json()
            .await?;
        Ok(body
            .0
            .unwrap_or_default()
            .0
            .into_iter()
            .filter_map(|(key, users)| {
                let perf = Perf::from_key(&key)?;
                let users = LeaderboardRaw { users };
                Some(TopList {
                    perf,
                    players: read_leaderboard(&users, &key),
                })
            })
            .filter(|list| !list.players.is_empty())
            .collect())
    }

    pub async fn search_players(&self, term: &str) -> CoreResult<Vec<PlayerSuggestion>> {
        if term.chars().count() < SEARCH_MIN {
            return Ok(Vec::new());
        }
        let body: Loose<SuggestionsRaw> = self
            .client()
            .get(
                "/api/player/autocomplete",
                &self.anonymous(UsageKind::Profile),
            )
            .query(&[("term", term), ("object", "true")])
            .read_json()
            .await?;
        Ok(read_suggestions(&body.0.unwrap_or_default()))
    }

    pub async fn activity(&self, username: &str) -> CoreResult<Vec<ActivityDay>> {
        let body = self
            .cached_fetch(&profile_key(username, "activity"), username, || async {
                self.client()
                    .get(
                        &format!("/api/user/{}/activity", path_segment(username)),
                        &self.anonymous(UsageKind::Profile),
                    )
                    .read_json()
                    .await
                    .map_err(|failure| no_such_user(username, failure))
            })
            .await?;
        Ok(read_activity(&body))
    }

    async fn timeline_players(&self) -> CoreResult<Vec<String>> {
        Ok(self
            .store()
            .accounts()
            .await?
            .into_iter()
            .filter(|row| !row.connected)
            .map(|row| row.username)
            .take(TIMELINE_PLAYERS)
            .collect())
    }

    pub async fn cached_timeline(&self) -> CoreResult<Vec<TimelineEntry>> {
        let mut entries = Vec::new();
        for name in &self.timeline_players().await? {
            let key = profile_key(name, "activity");
            if let Some(hit) = self.read_cache_or_log(&key, name).await {
                entries.extend(player_timeline(name, read_activity(&hit.value)));
            }
        }
        Ok(newest_first(entries))
    }

    pub async fn timeline(&self) -> CoreResult<Vec<TimelineEntry>> {
        let players = self.timeline_players().await?;
        let mut entries = Vec::new();
        let mut failure = None;
        let mut answered = players.is_empty();
        for name in &players {
            match self.activity(name).await {
                Ok(days) => {
                    answered = true;
                    entries.extend(player_timeline(name, days));
                }
                Err(cause) => {
                    self.host().log(
                        crate::host::Level::Warn,
                        "lichess",
                        &format!("Could not read {name}'s activity: {}", cause.message),
                    );
                    failure.get_or_insert(cause);
                }
            }
        }
        if !answered && let Some(cause) = failure {
            return Err(cause);
        }
        Ok(newest_first(entries))
    }

    pub async fn import_game(&self, account: &str, pgn: &str) -> CoreResult<ImportedGame> {
        let auth = self.optional_login(account, UsageKind::Profile).await;
        let answer: Loose<ImportRaw> = self
            .client()
            .post("/api/import", &auth)
            .form(&[("pgn", pgn)])
            .read_json()
            .await
            .map_err(|failure| match failure.kind {
                Some(ErrorKind::Refused) => {
                    CoreError::new(kchess_contracts::said::LICHESS_COULD_NOT_READ_THAT_GAME)
                }
                _ => failure,
            })?;
        match answer.0 {
            Some(ImportRaw { id, url }) if url.starts_with("https://") => {
                Ok(ImportedGame { id, url })
            }
            _ => Err(CoreError::new(
                kchess_contracts::said::LICHESS_RETURNED_AN_INVALID_IMPORT_RESPONSE,
            )),
        }
    }

    pub async fn player_notes(
        &self,
        account: &str,
        username: &str,
    ) -> CoreResult<Reply<Vec<PlayerNote>>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            let notes: List<NoteRaw> = self
                .client()
                .get(&format!("/api/user/{}/note", path_segment(username)), &auth)
                .read_json()
                .await
                .map_err(|failure| no_such_user(username, failure))?;
            let mut notes: Vec<PlayerNote> = each(&notes)
                .filter_map(|note| {
                    Some(PlayerNote {
                        text: text(&note.text)?,
                        date: note.date.0.unwrap_or(0),
                    })
                })
                .collect();
            notes.sort_by_key(|note| std::cmp::Reverse(note.date));
            Ok(notes)
        })
        .await
    }

    pub async fn add_player_note(
        &self,
        account: &str,
        username: &str,
        note: &str,
    ) -> CoreResult<Reply<()>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            self.client()
                .post(&format!("/api/user/{}/note", path_segment(username)), &auth)
                .form(&[("text", note)])
                .read_json::<IgnoredAny>()
                .await
                .map(|_| ())
                .map_err(|failure| no_such_user(username, failure))
        })
        .await
    }

    pub async fn set_bookmark(&self, account: &str, id: &str, on: bool) -> CoreResult<Reply<()>> {
        self.as_account(account, UsageKind::Games, |auth| async move {
            self.client()
                .post(&format!("/bookmark/{}", path_segment(id)), &auth)
                .query(&[("v", if on { "true" } else { "false" })])
                .send()
                .await
        })
        .await
    }

    pub async fn imported_games(&self, account: &str) -> CoreResult<Reply<Vec<UploadedGame>>> {
        self.as_account(account, UsageKind::Games, |auth| async move {
            let mut text = String::new();
            let mut full = false;
            let read = self
                .client()
                .get("/api/games/export/imports", &auth)
                .accept("application/x-chess-pgn")
                .lane(Lane::Export)
                .chunks(|chunk| {
                    text.push_str(chunk);
                    full = text.matches("[Event ").count() > IMPORTS_MAX;
                    if full {
                        return Err(CoreError::new(
                            kchess_contracts::said::ENOUGH_IMPORTED_GAMES,
                        ));
                    }
                    Ok(())
                })
                .await;
            if !full {
                read?;
            }
            Ok(read_imports(&text))
        })
        .await
    }

    pub async fn bookmarked_games(&self, account: &str) -> CoreResult<Reply<Vec<LichessGame>>> {
        self.as_account(account, UsageKind::Profile, |auth| async move {
            self.client()
                .get("/api/games/export/bookmarks", &auth)
                .query(&[
                    ("max", BOOKMARKS_MAX.to_string()),
                    ("moves", "false".to_string()),
                    ("opening", "true".to_string()),
                ])
                .lane(Lane::Export)
                .records("game", BOOKMARKS_MAX, |raw: GameJson| {
                    Some(normalize_game(&raw, account))
                })
                .await
        })
        .await
    }
}

fn label(perf: &str) -> String {
    perf_label(perf).unwrap_or(perf).to_string()
}

fn item(kind: ActivityKind, text: Said) -> ActivityItem {
    ActivityItem {
        kind,
        text,
        username: None,
        game_id: None,
        rating: None,
    }
}

fn score_text(score: &ScoreRaw) -> Option<Said> {
    let wins: fn(u64) -> Said = said::activity_wins;
    let mut said = [
        (count(&score.win), wins),
        (count(&score.loss), said::activity_losses),
        (count(&score.draw), said::activity_draws),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, words)| words(n));
    let first = said.next()?;
    Some(said.fold(first, said::comma_listed_pair))
}

fn rating_change(rp: &Loose<RatingRaw>) -> Option<RatingChange> {
    rp.0.as_ref().map(|rp| RatingChange {
        before: rp.before.round(),
        after: rp.after.round(),
    })
}

fn read_leaderboard(body: &LeaderboardRaw, perf: &str) -> Vec<LeaderboardEntry> {
    each(&body.users)
        .filter_map(|user| {
            let stats = user.perfs.0.as_ref()?.get(perf)?.0.as_ref()?;
            Some(LeaderboardEntry {
                username: text(&user.username)?,
                title: text(&user.title),
                rating: stats.rating.0?,
                progress: stats.progress.0.unwrap_or(0.0),
                online: user.online.0,
            })
        })
        .collect()
}

fn read_imports(text: &str) -> Vec<UploadedGame> {
    kchess_domain::pgn::parse_pgn(text)
        .iter()
        .filter(|game| {
            game.main_line().next().is_some() || kchess_domain::position::setup_fen(game).is_some()
        })
        .take(IMPORTS_MAX)
        .map(|game| {
            let tag = |name: &str| {
                game.header(name)
                    .map(str::trim)
                    .filter(|value| !value.is_empty() && *value != "?")
                    .map(str::to_string)
            };
            UploadedGame {
                white: tag("White").unwrap_or_else(|| "?".into()),
                black: tag("Black").unwrap_or_else(|| "?".into()),
                result: game
                    .header("Result")
                    .map_or(GameResult::Unknown, GameResult::parse),
                event: tag("Event"),
                date: tag("Date").filter(|date| date != "????.??.??"),
                pgn: kchess_domain::pgn::make_pgn(game),
            }
        })
        .collect()
}

fn read_suggestions(body: &SuggestionsRaw) -> Vec<PlayerSuggestion> {
    each(&body.result)
        .filter_map(|user| {
            Some(PlayerSuggestion {
                username: text(&user.name).or_else(|| text(&user.id))?,
                title: text(&user.title),
                online: user.online.0,
            })
        })
        .collect()
}

fn activity_items(day: &DayRaw) -> Vec<ActivityItem> {
    let mut items = Vec::new();
    game_items(day, &mut items);
    puzzle_items(day, &mut items);
    event_items(day, &mut items);
    follow_items(day, &mut items);
    community_items(day, &mut items);
    items
}

fn game_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let games = day.games.0.iter().flat_map(|games| &games.0);
    for (perf, score) in games {
        let Some(score) = &score.0 else { continue };
        let n = count(&score.win) + count(&score.loss) + count(&score.draw);
        let Some(said) = score_text(score) else {
            continue;
        };
        items.push(ActivityItem {
            rating: rating_change(&score.rp),
            ..item(
                ActivityKind::Games,
                said::activity_played_games(n, label(perf), said),
            )
        });
    }
}

fn puzzle_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    if let Some(puzzles) = day
        .puzzles
        .0
        .as_ref()
        .and_then(|puzzles| puzzles.score.0.as_ref())
    {
        let solved = count(&puzzles.win);
        let failed = count(&puzzles.loss);
        if solved + failed > 0 {
            let text = match (solved, failed) {
                (0, failed) => said::activity_failed_puzzles(failed),
                (solved, 0) => said::activity_solved_puzzles(solved),
                (solved, failed) => said::activity_solved_and_failed(solved, failed),
            };
            items.push(ActivityItem {
                rating: rating_change(&puzzles.rp),
                ..item(ActivityKind::Puzzles, text)
            });
        }
    }
    for (runs, name) in [
        (&day.storm, "Puzzle Storm"),
        (&day.racer, "Puzzle Racer"),
        (&day.streak, "Puzzle Streak"),
    ] {
        let Some(runs) = &runs.0 else { continue };
        let n = count(&runs.runs);
        if n > 0 {
            items.push(item(
                ActivityKind::Puzzles,
                said::activity_puzzle_runs(name, n, count(&runs.score)),
            ));
        }
    }
}

fn event_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let best = day
        .tournaments
        .0
        .iter()
        .flat_map(|tournaments| each(&tournaments.best));
    for best in best {
        let Some(name) = best.tournament.0.as_ref().and_then(|t| text(&t.name)) else {
            continue;
        };
        let (rank, games) = (count(&best.rank), count(&best.nb_games));
        let text = match best.rank_percent.0 {
            Some(percent) => said::activity_ranked_top(rank, name, percent, games),
            None => said::activity_ranked(rank, name, games),
        };
        items.push(item(ActivityKind::Tournament, text));
    }
    if let Some(moves) = &day.correspondence_moves.0
        && count(&moves.nb) > 0
    {
        let games = moves.games.0.as_ref().map_or(0, Vec::len) as u64;
        items.push(item(
            ActivityKind::Correspondence,
            said::activity_correspondence_moves(count(&moves.nb), games),
        ));
    }
    let ends = day.correspondence_ends.0.iter().flat_map(|ends| &ends.0);
    for (_, ended) in ends {
        let score = ended
            .0
            .as_ref()
            .and_then(|ended| ended.score.0.as_ref())
            .and_then(score_text);
        if let Some(score) = score {
            items.push(item(
                ActivityKind::Correspondence,
                said::activity_finished_correspondence(score),
            ));
        }
    }
}

fn follow_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let Some(follows) = &day.follows.0 else {
        return;
    };
    if let Some(followers) = &follows.followers.0 {
        let listed = followers.ids.0.as_ref().map_or(0, Vec::len) as u64;
        let gained = count(&followers.nb).max(listed);
        if gained > 0 {
            items.push(item(
                ActivityKind::Follow,
                said::activity_gained_followers(gained),
            ));
        }
    }
    let followed = follows
        .followed
        .0
        .iter()
        .flat_map(|followed| each(&followed.ids));
    for name in followed.filter(|name| !name.is_empty()) {
        items.push(ActivityItem {
            username: Some(name.clone()),
            ..item(ActivityKind::Follow, said::activity_started_following(name))
        });
    }
}

fn community_items(day: &DayRaw, items: &mut Vec<ActivityItem>) {
    let named = |list: &List<NamedRaw>| -> Vec<String> {
        each(list).filter_map(|entry| text(&entry.name)).collect()
    };
    for name in named(&day.studies) {
        items.push(item(
            ActivityKind::Study,
            said::activity_created_study(name),
        ));
    }
    for name in named(&day.teams) {
        items.push(item(ActivityKind::Team, said::activity_joined_team(name)));
    }
    for name in each(&day.posts).filter_map(|topic| text(&topic.topic_name)) {
        items.push(item(ActivityKind::Post, said::activity_posted_in(name)));
    }
    for name in named(&day.simuls) {
        items.push(item(
            ActivityKind::Simul,
            said::activity_took_part_in_simul(name),
        ));
    }
    for name in named(&day.practice) {
        items.push(item(ActivityKind::Puzzles, said::activity_practised(name)));
    }
    if let Some(months) = day.patron.0.as_ref().and_then(|patron| patron.months.0) {
        items.push(item(
            ActivityKind::Patron,
            said::activity_supported_lichess(months),
        ));
    }
    if day.stream.0 == Some(true) {
        items.push(item(ActivityKind::Stream, said::ACTIVITY_STREAMED));
    }
}

pub(crate) fn read_activity(body: &Value) -> Vec<ActivityDay> {
    let days: Vec<Loose<DayRaw>> = read(body).unwrap_or_default();
    days.iter()
        .filter_map(|day| {
            let day = day.0.as_ref()?;
            let items = activity_items(day);
            let start = day.interval.0.as_ref()?.start.0?;
            (!items.is_empty()).then_some(ActivityDay { start, items })
        })
        .collect()
}

fn newest_first(mut entries: Vec<TimelineEntry>) -> Vec<TimelineEntry> {
    entries.sort_by(|a, b| b.date.total_cmp(&a.date));
    entries.truncate(TIMELINE_SIZE);
    entries
}

fn player_timeline(name: &str, days: Vec<ActivityDay>) -> Vec<TimelineEntry> {
    days.into_iter()
        .flat_map(|day| {
            day.items.into_iter().map(move |item| TimelineEntry {
                date: day.start,
                player: name.to_string(),
                item,
            })
        })
        .collect()
}
