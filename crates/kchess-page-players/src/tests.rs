use super::Action;
use super::hours;
use super::played_perfs;
use super::title_choices;
use super::title_shown;
use gpui_kit::Focusable as _;
use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::types::PlayerNote;
use kchess_contracts::types::TournamentSystem;
use kchess_contracts::types::ViewPreference;
use kchess_ui_board::game::is_username;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui_kit::test::TestQueryExt as _;
use kchess_contracts::calls;
use kchess_contracts::types::{
    CachedProfile, ChesscomPlayer, Crosstable, FidePlayer, FideRatingHistory, FideRatingPoint,
    LeaderboardEntry, LichessRelation, LichessUser, MessageSent, PerfStats, PlayedTournament,
    PresenceReport, RatingSeries, Reply, TopList, UserPresence,
};
use kchess_contracts::{ErrorKind, Perf, Speed};
use kchess_ui_app::fixtures::signed_in;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use serde_json::json;

use super::PlayersPage;

const ACCOUNT: &str = "alice";
const RIVAL: &str = "Rival";
const ARENA: &str = "arena1";
const FIDE_ID: u64 = 46_616_543;

fn entry(username: &str, title: Option<&str>, rating: f64) -> LeaderboardEntry {
    LeaderboardEntry {
        username: username.into(),
        title: title.map(str::to_string),
        rating,
        progress: 0.,
        online: None,
    }
}

fn blitz_leaderboard() -> Vec<LeaderboardEntry> {
    vec![
        entry("GrandA", Some("GM"), 3100.),
        entry("Plain", None, 3000.),
        entry("Intl", Some("IM"), 2950.),
        entry("GrandB", Some("GM"), 2900.),
    ]
}

fn bullet_and_blitz_top_tens() -> Vec<TopList> {
    let ten = |name: &str, best: f64| {
        (0..10)
            .map(|place| entry(&format!("{name}{place}"), None, best - f64::from(place)))
            .collect()
    };
    vec![
        TopList {
            perf: Perf::Speed(Speed::Bullet),
            players: ten("BulletKing", 3200.),
        },
        TopList {
            perf: Perf::Speed(Speed::Blitz),
            players: ten("BlitzQueen", 3050.),
        },
    ]
}

fn profile(username: &str) -> LichessUser {
    serde_json::from_value(json!({
        "username": username,
        "perfs": { "blitz": { "rating": 1900, "games": 10 } },
        "count": { "all": 3 },
    }))
    .expect("a profile")
}

fn perf_stats() -> PerfStats {
    serde_json::from_value(json!({
        "perf": "blitz",
        "rating": 1900.4,
        "rank": 1234,
        "count": { "all": 10, "rated": 10, "win": 6, "loss": 3, "draw": 1 },
        "bestWins": [],
        "worstLosses": [],
        "winStreak": { "current": 1, "best": 3 },
        "lossStreak": { "current": 0, "best": 2 },
    }))
    .expect("a perf record")
}

fn played() -> PlayedTournament {
    serde_json::from_value(json!({
        "tournament": {
            "id": ARENA, "system": "arena", "name": "Hourly Blitz Arena", "status": "finished",
            "variant": "standard", "variantName": "Standard", "rated": true,
            "clock": { "limit": 180, "increment": 0 }, "nbPlayers": 80, "startsAt": 0,
            "playable": true,
        },
        "rank": 3, "score": 21, "games": 9,
    }))
    .expect("a tournament played")
}

fn chesscom_player(username: &str) -> ChesscomPlayer {
    serde_json::from_value(json!({
        "username": username,
        "ratings": [
            { "speed": "blitz", "rating": 1400, "win": 2, "draw": 0, "loss": 1 },
            { "speed": "rapid", "rating": 1500, "win": 30, "draw": 5, "loss": 10 },
        ],
    }))
    .expect("a Chess.com player")
}

fn fide_player() -> FidePlayer {
    FidePlayer {
        id: FIDE_ID,
        name: "Erigaisi, Arjun".into(),
        title: Some("GM".into()),
        federation: "IND".into(),
        year: Some(2003),
        inactive: false,
        standard: Some(2782),
        rapid: Some(2700),
        blitz: Some(2766),
    }
}

fn script_core(script: &Script, kid: &Arc<AtomicBool>) {
    let kid = kid.clone();
    script
        .answer::<calls::LoadData>(signed_in(&[ACCOUNT]))
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::SearchPlayers>(Vec::new())
        .answer::<calls::CachedProfile>(CachedProfile {
            profile: None,
            rating_history: None,
            profile_fetched_at: None,
        })
        .answer::<calls::LoginChecks>(Vec::new())
        .on::<calls::AccountKid>(move |_| Ok(Reply::Done(kid.load(Ordering::SeqCst))))
        .answer::<calls::SetViewPreference>(())
        .answer::<calls::Leaderboard>(blitz_leaderboard())
        .answer::<calls::TopPlayers>(bullet_and_blitz_top_tens())
        .on::<calls::Profile>(|call| Ok(profile(call.username.as_str())))
        .on::<calls::Presence>(|call| {
            Ok(PresenceReport {
                users: call
                    .usernames
                    .into_vec()
                    .iter()
                    .map(|name| {
                        let presence = UserPresence {
                            online: true,
                            playing: true,
                            ..Default::default()
                        };
                        (name.to_lowercase(), presence)
                    })
                    .collect(),
                latency_ms: 40,
            })
        })
        .on::<calls::Crosstable>(|call| {
            Ok(Crosstable {
                users: [(call.a.to_lowercase(), 2.5), (call.b.to_lowercase(), 1.5)]
                    .into_iter()
                    .collect(),
                nb_games: 4,
                matchup: None,
            })
        })
        .answer::<calls::Relation>(Reply::Done(LichessRelation {
            following: false,
            blocking: false,
        }))
        .answer::<calls::PlayerPerf>(perf_stats())
        .answer::<calls::RecentGames>(Vec::new())
        .answer::<calls::RatingHistory>(vec![RatingSeries {
            name: "Blitz".into(),
            points: vec![[2026, 0, 1, 1880], [2026, 0, 5, 1900]],
        }])
        .answer::<calls::Activity>(Vec::new())
        .answer::<calls::PlayedTournaments>(vec![played()])
        .answer::<calls::CreatedTournaments>(Vec::new())
        .answer::<calls::PlayerNotes>(Reply::Done(Vec::new()))
        .answer::<calls::AddPlayerNote>(Reply::Done(true))
        .answer::<calls::SendMessage>(Reply::Done(MessageSent { sent: true }))
        .answer::<calls::SetRelation>(Reply::Done(true))
        .answer::<calls::AddAccount>(signed_in(&[ACCOUNT]))
        .on::<calls::ChesscomPlayer>(|call| Ok(chesscom_player(call.username.as_str())))
        .answer::<calls::FidePlayer>(fide_player())
        .answer::<calls::FideRatings>(FideRatingHistory {
            standard: vec![
                FideRatingPoint {
                    year: 2025,
                    month: 1,
                    rating: 2750,
                },
                FideRatingPoint {
                    year: 2025,
                    month: 6,
                    rating: 2782,
                },
            ],
            rapid: Vec::new(),
            blitz: Vec::new(),
        });
}

struct Players(PageWindow<PlayersPage>);

impl std::ops::Deref for Players {
    type Target = PageWindow<PlayersPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Players {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    kid: bool,
    prepare: impl FnOnce(&Script, &mut gpui_kit::App),
) -> Players {
    let (mut app, script) = Started::scripted(cx);
    script_core(&script, &Arc::new(AtomicBool::new(kid)));
    app.with_window(|_, cx| {
        prepare(&script, cx);
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.check_logins(cx))
    });
    app.cx().run_until_parked();
    let size = gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(3000.));
    let mut players = Players(PageWindow::open(app, script, size, PlayersPage::new));
    players.settle();
    players
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Players {
    open_with(cx, false, |_, _| {})
}

impl Players {
    fn show(&mut self, name: &str) {
        self.on_page(|page, window, cx| page.show_player(name, window, cx));
    }

    fn actions(&mut self) -> Vec<Action> {
        let page = self.page.clone();
        self.app.with_window(|_, cx| page.read(cx).actions(cx))
    }

    fn type_text(&mut self, text: &str) {
        let input = self.read(|page| page.input.clone());
        self.drawn(|window, cx| {
            input.read(cx).focus_handle(cx).focus(window, cx);
            window.input(text, cx);
        });
        self.wait(Duration::from_secs(1));
    }

    fn clear_field(&mut self) {
        let input = self.read(|page| page.input.clone());
        self.drawn(|window, cx| {
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
        self.press("secondary-a");
        self.press("backspace");
        self.wait(Duration::from_secs(1));
    }

    fn typed(&mut self) -> String {
        let input = self.read(|page| page.input.clone());
        self.app
            .with_window(|_, cx| input.read(cx).value().to_string())
    }
}

#[gpui_kit::test]
fn block_asks_first_and_unblock_does_not(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-more");
    players.click_label("Block");
    assert_eq!(
        players.script.count::<calls::SetRelation>(),
        0,
        "asked first"
    );
    players.click("ok");
    let set = players.script.calls::<calls::SetRelation>();
    assert_eq!(set.len(), 1);
    assert_eq!(set[0][1].as_str(), Some(RIVAL));
    assert_eq!(set[0][2].as_str(), Some("block"));
    assert!(players.read(|page| page.relation.is_some_and(|relation| relation.blocking)));
    players.click("players-more");
    players.click_label("Unblock");
    let set = players.script.calls::<calls::SetRelation>();
    assert_eq!(set.len(), 2, "no question");
    assert_eq!(set[1][2].as_str(), Some("unblock"));
    assert!(players.read(|page| page.relation.is_some_and(|relation| !relation.blocking)));
}

impl Players {
    fn titles_shown(&mut self) -> Option<String> {
        let titles = kchess_ui::text::players::LEADERBOARD_TITLES.text();
        self.drawn(|window, _| {
            window
                .try_find_by_label(&titles)
                .and_then(|element| element.value().map(str::to_string))
        })
    }
}

#[gpui_kit::test]
fn the_title_filter_relabels_itself_when_the_language_changes(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    use_language_on_this_thread(Some(Language::English));
    let mut players = open(cx);
    let english = players.titles_shown();
    use_language_on_this_thread(Some(Language::German));
    players.in_window(|_, cx| kchess_ui::relabel::announce(cx));
    players.settle();
    let german = players.titles_shown();
    let all_in_german = kchess_ui::text::players::ALL_PLAYERS.text().to_string();
    use_language_on_this_thread(None);
    assert_eq!(english.as_deref(), Some("All players"));
    assert_ne!(all_in_german, "All players");
    assert_eq!(german, Some(all_in_german));
}

#[gpui_kit::test]
fn toolbar_back_returns_from_a_profile_to_the_leaderboard(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.on_page(|page, window, cx| {
        assert!(page.can_step(-1, cx));
        assert!(!page.can_step(1, cx));
        page.step(-1, window, cx);
        assert!(page.profile.is_none());
        assert!(!page.can_step(-1, cx));
    });
}

#[gpui_kit::test]
fn forward_restores_the_player_from_each_directory(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let round_trip = |players: &mut Players| {
        players.on_page(|page, window, cx| page.step(-1, window, cx));
        players.on_page(|page, window, cx| {
            assert!(page.can_step(1, cx));
            page.step(1, window, cx);
        });
    };
    players.show(RIVAL);
    round_trip(&mut players);
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
    players.on_page(|page, window, cx| page.show_fide(FIDE_ID, window, cx));
    round_trip(&mut players);
    assert_eq!(
        players.read(|page| page.fide.as_ref().map(|p| p.id)),
        Some(FIDE_ID)
    );
    players.on_page(|page, window, cx| {
        page.step(-1, window, cx);
        page.choose_fide(false, window, cx);
        page.choose_site(super::GameSite::Chesscom, window, cx);
        page.pick_name(RIVAL.to_string(), window, cx);
    });
    round_trip(&mut players);
    assert_eq!(
        players.read(|page| page.shown_name()).as_deref(),
        Some(RIVAL)
    );
}

#[gpui_kit::test]
fn the_leaderboard_lists_the_speed_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let asked = players.script.calls::<calls::Leaderboard>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some("blitz"));
    for row in 0..4usize {
        assert!(players.shows(("players-board-row", row)), "row {row}");
    }
    assert!(players.actions().is_empty(), "no player is open");
}

#[gpui_kit::test]
fn the_leaderboard_shows_one_title(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |_, cx| {
        kchess_ui_app::prefs::set(
            cx,
            ViewPreference::LeaderboardTitle(Some(kchess_contracts::types::LeaderboardTitles::Gm)),
        );
    });
    assert!(players.shows(("players-board-row", 0usize)));
    assert!(players.shows(("players-board-row", 3usize)));
    assert!(!players.shows(("players-board-row", 1usize)));
    assert!(!players.shows(("players-board-row", 2usize)));
    players.on_page(|page, _, cx| {
        page.show_titles(kchess_contracts::types::LeaderboardTitles::Wgm, cx)
    });
    assert!(!players.shows(("players-board-row", 0usize)));
    players.click("players-board-all");
    assert!(players.shows(("players-board-row", 1usize)));

    let starts = players.drawn(|window, _| {
        [0usize, 1, 2].map(|row| window.find(("players-board-player", row)).bounds().origin.x)
    });
    assert!(starts.iter().all(|x| *x == starts[0]), "{starts:?}");
    let kept = players
        .app
        .with_window(|_, cx| kchess_ui_app::prefs::get(cx).leaderboard_title);
    assert_eq!(kept, Some(kchess_contracts::types::LeaderboardTitles::All));
}

#[gpui_kit::test]
fn all_categories_lists_every_top_ten(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.on_page(|page, _, cx| {
        page.board_perf = kchess_contracts::types::LeaderboardCategory::Top;
        page.load_board(cx);
    });
    assert_eq!(players.script.count::<calls::TopPlayers>(), 1);
    assert_eq!(
        players.label(("players-tops-category", 0usize)).as_deref(),
        Some("Bullet")
    );
    assert_eq!(
        players.label(("players-tops-row", 0usize)).as_deref(),
        Some("1. BulletKing0, 3200")
    );

    assert_eq!(
        players.label(("players-tops-row", 10usize)).as_deref(),
        Some("1. BlitzQueen0, 3050")
    );
    players.click(("players-tops-category", 0usize));
    assert!(!players.shows("players-tops"));
    let asked = players.script.calls::<calls::Leaderboard>();
    assert_eq!(
        asked.last().expect("a leaderboard")[0].as_str(),
        Some("bullet")
    );
    assert!(players.shows(("players-board-row", 0usize)));
}

#[gpui_kit::test]
fn all_categories_stay_loaded_while_the_other_site_is_looked_at(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.on_page(|page, _, cx| {
        page.board_perf = kchess_contracts::types::LeaderboardCategory::Top;
        page.load_board(cx);
    });
    players.click(("players-site", 1usize));
    players.click(("players-site", 0usize));
    assert!(players.shows("players-tops"));
    assert_eq!(players.script.count::<calls::TopPlayers>(), 1);
}

#[gpui_kit::test]
fn a_failed_leaderboard_can_be_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail::<calls::Leaderboard>("Lichess is down for maintenance.");
    });
    assert!(players.shows("players-board-retry"));
    assert!(!players.shows(("players-board-row", 0usize)));
    players
        .script
        .answer::<calls::Leaderboard>(blitz_leaderboard());
    players.click("players-board-retry");
    assert!(players.shows(("players-board-row", 0usize)));
}

#[gpui_kit::test]
fn a_player_looked_up_shows_their_profile_and_record(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
    assert_eq!(players.typed(), RIVAL);
    assert!(!players.shows("players-board"), "the leaderboard gives way");
    assert_eq!(players.label("players-rating").as_deref(), Some("1900"));
    let perf = players.script.calls::<calls::PlayerPerf>();
    assert_eq!(perf[0][1].as_str(), Some("blitz"));
    assert!(players.read(|page| page.status.as_ref().is_some_and(|status| status.playing)));
    let me = players.read(|page| page.extras_account.clone());
    assert_eq!(me.as_deref(), Some(ACCOUNT));
    assert_eq!(
        players
            .read(|page| page.score_line(Some(ACCOUNT), RIVAL))
            .as_deref(),
        Some("You (@alice) 2.5 – 1.5 Rival over 4 games")
    );
    assert!(players.shows(("players-played", 0usize)));
    assert!(!players.shows("rating-speeds-retry"));
    assert_eq!(
        players.actions(),
        [
            Action::Follow,
            Action::Challenge,
            Action::Message,
            Action::Watch
        ]
    );

    players.show(RIVAL);
    assert_eq!(players.script.count::<calls::Profile>(), 1);
}

#[gpui_kit::test]
fn challenge_watch_and_a_tournament_open_the_other_pages(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-challenge");
    players.click("players-watch");
    players.click(("players-played", 0usize));
    players.on_page(|page, window, cx| page.act(Action::Challenge, window, cx));
    assert_eq!(
        players.opened(),
        [
            format!("Online:{:?}", Link::ChallengePlayer(RIVAL.into())),
            format!("Watch:{:?}", Link::WatchPlayer(RIVAL.into())),
            format!(
                "Tournaments:{:?}",
                Link::Tournament {
                    system: TournamentSystem::Arena,
                    id: ARENA.into(),
                }
            ),
            format!("Online:{:?}", Link::ChallengePlayer(RIVAL.into())),
        ]
    );
}

#[gpui_kit::test]
fn follow_adds_the_player(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-follow");
    let added = players.script.calls::<calls::AddAccount>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][0].as_str(), Some(RIVAL));
}

#[gpui_kit::test]
fn a_message_is_sent_from_the_dialog(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players.click("players-message");
    assert!(players.shows("message-send"));
    players.drawn(|window, cx| window.input("Good game!", cx));
    players.click("message-send");
    let sent = players.script.calls::<calls::SendMessage>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(sent[0][1].as_str(), Some(RIVAL));
    assert_eq!(sent[0][2].as_str(), Some("Good game!"));
    assert!(!players.shows("message-send"), "the dialog closed");
}

#[gpui_kit::test]
fn a_message_that_needs_a_reconnect_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.answer::<calls::SendMessage>(Reply::NeedsReconnect);
    });
    players.show(RIVAL);
    players.click("players-message");
    players.drawn(|window, cx| window.input("Hello", cx));
    players.click("message-send");
    assert!(players.shows("message-reconnect"));
    assert!(players.shows("message-send"), "the dialog stays");
}

#[gpui_kit::test]
fn a_refused_message_says_why_in_the_dialog(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail::<calls::SendMessage>("You cannot message this player.");
    });
    players.show(RIVAL);
    players.click("players-message");
    players.drawn(|window, cx| window.input("Hello", cx));
    players.click("message-send");
    assert_eq!(
        players.label("message-error").as_deref(),
        Some("You cannot message this player.")
    );
}

#[gpui_kit::test]
fn a_note_is_added(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    assert!(players.read(PlayersPage::notes_read));
    players
        .script
        .answer::<calls::PlayerNotes>(Reply::Done(vec![PlayerNote {
            text: "Plays the London".into(),
            date: 0,
        }]));
    players.click("players-note-add");
    players.drawn(|window, cx| window.input("Plays the London", cx));
    players.click("players-note-save");
    let added = players.script.calls::<calls::AddPlayerNote>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][2].as_str(), Some("Plays the London"));
    assert_eq!(
        players.label(("players-note", 0usize)).as_deref(),
        Some("Plays the London")
    );
}

#[gpui_kit::test]
fn notes_that_cannot_be_read_say_why(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.answer::<calls::PlayerNotes>(Reply::NeedsReconnect);
    });
    players.show(RIVAL);
    assert!(players.shows("players-notes-reconnect"));
    players
        .script
        .answer::<calls::PlayerNotes>(Reply::Done(Vec::new()));
    players.sign_in_again("players-notes-reconnect");
    assert!(!players.shows("players-notes-reconnect"));
    assert!(players.read(PlayersPage::notes_read));
    players
        .script
        .fail::<calls::PlayerNotes>("Lichess timed out.");
    players.show("Other");
    assert!(players.shows("players-notes-retry"));
    players
        .script
        .answer::<calls::PlayerNotes>(Reply::Done(Vec::new()));
    players.click("players-notes-retry");
    assert!(players.read(PlayersPage::notes_read));
    assert!(!players.shows("players-notes-retry"));
}

#[gpui_kit::test]
fn kid_mode_offers_no_message_and_no_notes(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, true, |_, _| {});
    players.show(RIVAL);
    assert!(players.shows("players-challenge"));
    assert!(!players.shows("players-message"));
    assert!(!players.shows("players-note-add"));
    assert!(!players.read(PlayersPage::notes_read));
    assert_eq!(players.script.count::<calls::PlayerNotes>(), 0);
    assert!(!players.actions().contains(&Action::Message));
}

#[gpui_kit::test]
fn what_lichess_does_not_send_is_said(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script
            .fail::<calls::Presence>("Lichess timed out.")
            .fail::<calls::Crosstable>("Lichess timed out.")
            .fail::<calls::PlayerPerf>("Lichess timed out.")
            .fail::<calls::RecentGames>("Not found.")
            .fail::<calls::Activity>("Lichess timed out.")
            .fail::<calls::PlayedTournaments>("Lichess timed out.");
    });
    players.show(RIVAL);
    let mut failed = players.read(|page| page.extras_failed.clone());
    failed.sort_unstable();
    assert_eq!(
        failed.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["online status", "your record"]
    );
    assert!(players.shows("players-stats-retry"));
    assert!(players.shows("players-games-retry"));
    assert!(players.read(|page| page.days_error));
    assert!(players.shows("players-events-retry"));
    assert!(
        !players.actions().contains(&Action::Watch),
        "not known to play"
    );
    players.script.answer::<calls::PlayerPerf>(perf_stats());
    players.click("players-stats-retry");
    assert_eq!(players.label("players-rating").as_deref(), Some("1900"));
    players.script.answer::<calls::RecentGames>(Vec::new());
    players.click("players-games-retry");
    assert!(!players.shows("players-games-retry"));
    players
        .script
        .answer::<calls::PlayedTournaments>(vec![played()]);
    players.click("players-events-retry");
    assert!(players.shows(("players-played", 0usize)));
}

impl Players {
    fn arenas_and_activity_asked(&self) -> [usize; 3] {
        [
            self.script.count::<calls::PlayedTournaments>(),
            self.script.count::<calls::CreatedTournaments>(),
            self.script.count::<calls::Activity>(),
        ]
    }
}

#[gpui_kit::test]
fn arenas_wait_for_the_recent_games(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let games = players.script.hold::<calls::RecentGames>();
    players.show(RIVAL);
    assert_eq!(players.arenas_and_activity_asked(), [0, 0, 1]);
    assert!(players.shows("players-events-loading"));
    games.release();
    players.settle();
    assert_eq!(players.arenas_and_activity_asked(), [1, 1, 1]);
    assert!(players.shows(("players-played", 0usize)));
}

#[gpui_kit::test]
fn activity_waits_for_the_rating_history(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let history = players.script.hold::<calls::RatingHistory>();
    players.show(RIVAL);
    assert_eq!(players.arenas_and_activity_asked(), [1, 1, 0]);
    assert!(players.shows("players-days-loading"));
    history.release();
    players.settle();
    assert_eq!(players.arenas_and_activity_asked(), [1, 1, 1]);
    assert!(!players.shows("players-days-loading"));
}

#[gpui_kit::test]
fn activity_does_not_wait_for_a_rebuilt_chart(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.answer::<calls::RatingHistory>(Vec::new());
    });
    let games = players.script.hold::<calls::RecentGames>();
    players.show(RIVAL);
    assert_eq!(games.waiting(), 2, "the recent games and the rebuilt chart");
    assert_eq!(players.arenas_and_activity_asked(), [0, 0, 1]);
}

#[gpui_kit::test]
fn failed_games_and_chart_still_load_arenas_and_activity_once(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script
            .fail::<calls::RecentGames>("Not found.")
            .fail::<calls::RatingHistory>("Lichess timed out.");
    });
    players.show(RIVAL);
    assert_eq!(players.arenas_and_activity_asked(), [1, 1, 1]);
    let asked = players.script.count::<calls::RatingHistory>();
    players.click("rating-speeds-retry");
    players.click("players-games-retry");
    assert_eq!(
        players.script.count::<calls::RatingHistory>(),
        asked + 2,
        "both retries asked again"
    );
    assert_eq!(
        players.arenas_and_activity_asked(),
        [1, 1, 1],
        "a retry reloads nothing else"
    );
}

#[gpui_kit::test]
fn a_replaced_lookup_starts_no_arenas_or_activity(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let games = players.script.hold::<calls::RecentGames>();
    let history = players.script.hold::<calls::RatingHistory>();
    players.show("First");
    let profile = players.script.hold::<calls::Profile>();
    players.show("Second");
    games.release();
    history.release();
    players.settle();
    assert_eq!(players.arenas_and_activity_asked(), [0, 0, 0]);
    profile.release();
    players.settle();
    assert_eq!(players.arenas_and_activity_asked(), [1, 1, 1]);
}

#[gpui_kit::test]
fn a_withheld_rating_history_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.answer::<calls::RatingHistory>(Vec::new());
    });
    players.show(RIVAL);
    assert!(players.shows("rating-speeds-retry"));

    let rated = players.script.calls::<calls::RecentGames>();
    assert!(rated.iter().any(|args| args[1].as_bool() == Some(true)));
    let asked = players.script.count::<calls::RatingHistory>();
    players.click("rating-speeds-retry");
    assert_eq!(players.script.count::<calls::RatingHistory>(), asked + 1);
}

#[gpui_kit::test]
fn a_player_lookup_checks_the_name_and_survives_a_failed_request(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail::<calls::Profile>("Lichess could not be reached.");
    });
    players.type_text("!");
    players.press("enter");
    assert_eq!(
        players.label("players-error").as_deref(),
        Some("Lichess usernames are 2–30 letters, digits, - or _")
    );
    assert_eq!(players.script.count::<calls::Profile>(), 0);
    players.clear_field();
    players.type_text("carol");
    players.press("enter");
    assert_eq!(players.script.count::<calls::Profile>(), 1);
    let error = players.label("players-error").unwrap_or_default();
    assert!(
        !error.is_empty() && !error.starts_with("Lichess usernames"),
        "{error}"
    );
    assert_eq!(players.typed(), "carol");
    assert_eq!(players.read(|page| page.username()), None);
}

#[gpui_kit::test]
fn the_player_search_drops_a_stale_message_and_forgets_recent_names(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut players = open_with(cx, false, |_, cx| {
        kchess_ui_app::prefs::set(
            cx,
            ViewPreference::PlayersRecent(Some(vec!["alice".into(), "bob".into()])),
        );
    });
    players.type_text("!");
    players.press("enter");
    assert!(players.shows("players-error"));
    players.type_text("x");
    assert!(!players.shows("players-error"));
    players.clear_field();
    assert!(players.shows(("players-suggestion", 1usize)));
    players.click("players-recent-clear");
    assert!(!players.shows(("players-suggestion", 0usize)));
    let kept = players
        .app
        .with_window(|_, cx| kchess_ui_app::prefs::get(cx).players_recent.clone());
    assert_eq!(kept, Some(Vec::new()));
}

#[gpui_kit::test]
fn a_player_is_found_and_left_for_the_leaderboard(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.type_text(RIVAL);
    assert_eq!(
        players.label("players-match-typed").as_deref(),
        Some("Look up Rival")
    );
    players.press("enter");
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
    players.step_back();
    assert_eq!(players.typed(), "");
    assert_eq!(players.read(|page| page.username()), None);
    assert!(players.shows(("players-board-row", 0usize)));
}

#[gpui_kit::test]
fn an_earlier_lookup_answering_late_is_dropped(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let hold = players.script.hold::<calls::Profile>();
    players.show("First");
    players.show("Second");
    assert_eq!(hold.held(), 2);
    hold.release_one(1);
    players.app.cx().run_until_parked();
    hold.release_one(0);
    players.app.cx().run_until_parked();
    assert_eq!(
        players.read(|page| page.username()).as_deref(),
        Some("Second")
    );
    assert_eq!(players.typed(), "Second");
}

#[gpui_kit::test]
fn a_superseded_lookup_is_cancelled(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let activity = players.script.hold::<calls::Activity>();
    players.show("First");
    players.app.cx().run_until_parked();
    assert_eq!(activity.waiting(), 1, "First's activity is on its way");
    let profile = players.script.hold::<calls::Profile>();
    players.show("Second");
    players.app.cx().run_until_parked();
    assert_eq!(activity.waiting(), 0, "First's activity was cancelled");
    players.show("Third");
    players.app.cx().run_until_parked();
    assert_eq!(profile.held(), 2, "both were asked");
    assert_eq!(profile.waiting(), 1, "Second's lookup was cancelled");
    profile.release();
    players.app.cx().run_until_parked();
    assert_eq!(
        players.read(|page| page.username()).as_deref(),
        Some("Third")
    );
}

#[gpui_kit::test]
fn an_invalid_search_replaces_the_lookup_on_its_way(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let hold = players.script.hold::<calls::Profile>();
    let (loading, stale) = players.on_page(|page, window, cx| {
        page.lookup(Some("Alice".into()), window, cx);
        let asked = page.profile_loading.current();
        page.lookup(Some("a".into()), window, cx);
        (
            page.profile_loading.busy(),
            page.profile_loading.is_current(asked),
        )
    });
    assert!(!loading && !stale);
    hold.release();
    players.app.cx().run_until_parked();
    assert_eq!(players.read(|page| page.username()), None);
}

#[gpui_kit::test]
fn another_account_reads_the_record_again(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    assert_eq!(players.script.count::<calls::Crosstable>(), 1);
    players.app.with_account("bob", true);
    players.app.cx().run_until_parked();
    let asked = players.script.calls::<calls::Crosstable>();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1][0].as_str(), Some("bob"));
}

#[gpui_kit::test]
fn a_chesscom_player_is_looked_up(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.click(("players-site", 1usize));
    assert!(!players.shows("players-board"));
    players.type_text("e2e_erin");
    players.press("enter");
    assert!(players.shows("players-chesscom"));
    assert_eq!(
        players.read(|page| page.chesscom.as_ref().map(|player| player.username.clone())),
        Some("e2e_erin".to_string())
    );
    assert_eq!(players.read(|page| page.username()), None);
    players
        .script
        .fail::<calls::ChesscomPlayer>("Chess.com has no player by that name.");
    players.clear_field();
    players.type_text("nobody_here");
    players.press("enter");
    assert!(players.shows("players-error"));

    players.click(("players-site", 0usize));
    assert!(players.shows_label("Lichess username"));
    assert!(!players.shows("players-chesscom"));
}

#[gpui_kit::test]
fn a_fide_card_opens_by_id(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show(RIVAL);
    players
        .app
        .with_window(|window, cx| super::open_fide_player(FIDE_ID, window, cx));
    players.app.cx().run_until_parked();
    assert!(players.shows("players-fide-card"));
    assert_eq!(players.read(|page| page.username()), None);
    assert_eq!(players.script.count::<calls::FideRatings>(), 1);
    assert_eq!(players.typed(), "Erigaisi, Arjun");
    players.step_back();
    assert!(!players.shows("players-fide-card"));
}

#[gpui_kit::test]
fn a_missing_fide_player_says_so(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail::<calls::FidePlayer>("FIDE has no player with that id.");
    });
    players.on_page(|page, window, cx| page.show_fide(1, window, cx));
    assert!(players.shows("players-error"));
    assert!(!players.shows("players-fide-card"));
}

#[gpui_kit::test]
fn a_profile_link_opens_the_player(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players
        .app
        .with_window(|window, cx| super::open_player(RIVAL, window, cx));
    players.app.cx().run_until_parked();
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
}

#[test]
fn usernames_are_checked_before_asking() {
    assert!(is_username("Magnus_C-1"));
    assert!(!is_username("a"));
    assert!(!is_username("two words"));
    assert!(!is_username(&"x".repeat(31)));
}

#[test]
fn played_speeds_come_most_played_first() {
    let profile: LichessUser = serde_json::from_value(json!({ "perfs": {
        "blitz": { "games": 10 },
        "rapid": { "games": 40 },
        "bullet": { "games": 0 },
        "puzzle": { "games": 900 },
    }}))
    .expect("a user");
    let keys: Vec<_> = played_perfs(&profile)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    assert_eq!(keys, ["rapid", "blitz"]);
}

#[test]
fn play_time_reads_in_hours_or_minutes() {
    assert_eq!(hours(7200.), "2 h");
    assert_eq!(hours(1500.), "25 min");
}

#[test]
fn titles_are_offered_as_the_board_holds_them() {
    let board = [
        entry("p", Some("GM"), 2500.),
        entry("p", None, 2500.),
        entry("p", Some("IM"), 2500.),
        entry("p", Some("GM"), 2500.),
    ];
    let labels = |chosen: kchess_contracts::types::LeaderboardTitles| {
        title_choices(&board, chosen)
            .into_iter()
            .map(|choice| choice.label.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        labels(kchess_contracts::types::LeaderboardTitles::All),
        ["All players", "Titled (3)", "GM (2)", "IM (1)"]
    );

    assert_eq!(
        labels(kchess_contracts::types::LeaderboardTitles::Wgm),
        ["All players", "Titled (3)", "GM (2)", "IM (1)", "WGM (0)"]
    );
    assert!(!title_shown(
        kchess_contracts::types::LeaderboardTitles::Titled,
        Some("BOT")
    ));
    assert!(!title_shown(
        kchess_contracts::types::LeaderboardTitles::Gm,
        None
    ));
}

#[gpui_kit::test]
fn a_chesscom_player_takes_the_place_of_a_fide_player(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.on_page(|page, window, cx| page.show_fide(FIDE_ID, window, cx));
    assert!(players.shows("players-fide-card"));
    players.on_page(|page, window, cx| {
        page.choose_fide(false, window, cx);
        page.choose_site(super::GameSite::Chesscom, window, cx);
        page.pick_name(RIVAL.to_string(), window, cx);
    });
    assert!(players.shows("players-chesscom"));
    assert!(!players.shows("players-fide-card"));
    players.on_page(|page, window, cx| page.step(-1, window, cx));
    players.on_page(|page, window, cx| page.step(1, window, cx));
    assert!(players.shows("players-chesscom"));
}

#[gpui_kit::test]
fn an_invalid_search_leaves_the_shown_player_loading(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let games = players.script.hold::<calls::RecentGames>();
    let days = players.script.hold::<calls::Activity>();
    players.show(RIVAL);
    players.on_page(|page, window, cx| page.lookup(Some("!".into()), window, cx));
    assert!(players.shows("players-error"));
    games.release();
    days.release();
    players.app.cx().run_until_parked();
    assert_eq!(players.read(|page| page.username()).as_deref(), Some(RIVAL));
    assert!(players.read(|page| page.games.is_some() && page.days.is_some()));

    let profile = players.script.hold::<calls::Profile>();
    players.show("Second");
    players.on_page(|page, window, cx| page.lookup(Some("!".into()), window, cx));
    profile.release();
    players.app.cx().run_until_parked();
    assert_eq!(
        players.read(|page| page.username()),
        None,
        "the search for another had already let this player's cards go"
    );
}

#[gpui_kit::test]
fn the_player_shown_wins_over_a_lookup_on_its_way(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.show("First");
    let hold = players.script.hold::<calls::Profile>();
    players.show("Second");
    players.show("First");
    hold.release();
    players.app.cx().run_until_parked();
    assert_eq!(
        players.read(|page| page.username()).as_deref(),
        Some("First")
    );
    assert!(players.read(|page| page.games.is_some()));

    let other = FIDE_ID + 1;
    players.on_page(|page, window, cx| page.show_fide(FIDE_ID, window, cx));
    let hold = players.script.hold::<calls::FidePlayer>();
    players.on_page(|page, window, cx| page.show_fide(other, window, cx));
    players.on_page(|page, window, cx| page.show_fide(FIDE_ID, window, cx));
    hold.release();
    players.app.cx().run_until_parked();
    let asked = players.script.calls::<calls::FidePlayer>();
    assert_eq!(asked.last().expect("a FIDE lookup")[0], FIDE_ID);
}

#[gpui_kit::test]
fn a_player_left_unanswered_loads_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script
            .fail_as::<calls::Leaderboard>(ErrorKind::Offline)
            .fail_as::<calls::Profile>(ErrorKind::Offline);
    });
    players.on_page(|page, window, cx| page.show_player(RIVAL, window, cx));
    assert!(players.shows("players-error") && players.shows("players-board-retry"));
    players.when_lichess_answers_again(|script| {
        script_core(script, &Arc::default());
    });
    assert!(!players.shows("players-error"));
    assert!(players.read(|page| page.profile.is_some()));
    assert_eq!(players.script.count::<calls::Profile>(), 2);
    assert_eq!(players.script.count::<calls::Leaderboard>(), 2);
}

#[gpui_kit::test]
fn a_players_cards_left_unanswered_load_alone_once_lichess_answers_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut players = open_with(cx, false, |script, _| {
        script
            .fail_as::<calls::PlayerPerf>(ErrorKind::Offline)
            .fail_as::<calls::RecentGames>(ErrorKind::TimedOut);
    });
    players.on_page(|page, window, cx| page.show_player(RIVAL, window, cx));
    assert!(players.shows("players-stats-retry") && players.shows("players-games-retry"));
    players.when_lichess_answers_again(|script| script_core(script, &Arc::default()));
    assert!(!players.shows("players-stats-retry") && !players.shows("players-games-retry"));
    assert_eq!(players.script.count::<calls::Profile>(), 1);
    assert_eq!(players.script.count::<calls::PlayerPerf>(), 2);
}

#[gpui_kit::test]
fn a_player_loads_again_after_lichess_was_down_but_not_after_a_rate_limit(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail_as::<calls::Profile>(ErrorKind::RateLimited);
    });
    players.on_page(|page, window, cx| page.show_player(RIVAL, window, cx));
    assert!(players.shows("players-error") && !players.waits_for_lichess());
    players
        .script
        .fail_as::<calls::Profile>(ErrorKind::Unavailable);
    players.on_page(|page, window, cx| page.show_player(RIVAL, window, cx));
    players.when_lichess_answers_again(|script| {
        script_core(script, &Arc::default());
    });
    assert!(players.read(|page| page.profile.is_some()));
    assert_eq!(players.script.count::<calls::Profile>(), 3);
}

#[gpui_kit::test]
fn a_fide_player_left_unanswered_loads_once_lichess_answers_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail_as::<calls::FidePlayer>(ErrorKind::Offline);
    });
    players.on_page(|page, window, cx| page.show_fide(FIDE_ID, window, cx));
    assert!(!players.shows("players-fide-card"));
    players.when_lichess_answers_again(|script| {
        script_core(script, &Arc::default());
    });
    assert!(players.shows("players-fide-card"));
    assert_eq!(players.script.count::<calls::FidePlayer>(), 2);

    players
        .script
        .fail_as::<calls::FidePlayer>(ErrorKind::Offline);
    players.on_page(|page, window, cx| page.show_fide(1, window, cx));
    assert!(players.waits_for_lichess());
    players.clear_field();
    players.type_text("new");
    assert!(!players.waits_for_lichess());
}

#[gpui_kit::test]
fn a_name_being_typed_is_left_alone_when_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail_as::<calls::Profile>(ErrorKind::Offline);
    });
    players.on_page(|page, window, cx| page.show_player(RIVAL, window, cx));
    assert!(players.shows("players-error"));
    assert!(players.waits_for_lichess());
    players.clear_field();
    players.type_text("new");
    assert!(!players.waits_for_lichess());
    assert_eq!(players.typed(), "new");
}

#[gpui_kit::test]
fn a_name_typed_while_a_player_loads_is_kept(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open_with(cx, false, |script, _| {
        script.fail_as::<calls::Profile>(ErrorKind::Offline);
    });
    players.on_page(|page, window, cx| page.show_player(RIVAL, window, cx));
    script_core(&players.script, &Arc::default());
    let held = players.script.hold::<calls::Profile>();
    players.on_page(|page, window, cx| page.lookup(None, window, cx));
    players.clear_field();
    players.type_text("new");
    held.release();
    players.settle();
    assert!(players.read(|page| page.profile.is_some()));
    assert_eq!(players.typed(), "new");
}

#[gpui_kit::test]
fn a_player_is_shown_under_the_name_lichess_gives(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    players.on_page(|page, window, cx| page.show_player(&RIVAL.to_uppercase(), window, cx));
    let named = players.read(|page| page.profile.as_ref().map(|found| found.username.clone()));
    assert_eq!(Some(players.typed()), named);
}

fn asked_about_a_player(players: &Players) -> Vec<(&'static str, usize)> {
    let script = &players.script;
    vec![
        ("profile", script.count::<calls::Profile>()),
        ("performance", script.count::<calls::PlayerPerf>()),
        ("notes", script.count::<calls::PlayerNotes>()),
        ("relation", script.count::<calls::Relation>()),
        ("crosstable", script.count::<calls::Crosstable>()),
        ("presence", script.count::<calls::Presence>()),
        ("games", script.count::<calls::RecentGames>()),
        ("history", script.count::<calls::RatingHistory>()),
        ("played", script.count::<calls::PlayedTournaments>()),
        ("organised", script.count::<calls::CreatedTournaments>()),
        ("activity", script.count::<calls::Activity>()),
    ]
}

fn total(asked: &[(&'static str, usize)]) -> usize {
    asked.iter().map(|(_, count)| count).sum()
}

impl Players {
    fn leave(&mut self) {
        let page = self.page.clone();
        self.app
            .with_window(|window, cx| PlayersPage::hidden(&page, window, cx));
        self.app.cx().run_until_parked();
    }

    fn come_back(&mut self) {
        let page = self.page.clone();
        self.app
            .with_window(|window, cx| PlayersPage::shown(&page, false, window, cx));
        self.app.cx().run_until_parked();
    }

    fn nothing_is_loading_or_failed(&mut self) -> bool {
        self.read(|page| {
            page.stats.is_some()
                && page.record.is_some()
                && page.status.is_some()
                && page.relation.is_some()
                && page.notes.is_some()
                && page.games.is_some()
                && page.days.is_some()
                && matches!(page.events.played, Some(Ok(_)))
                && matches!(page.events.organised, Some(Ok(_)))
                && page.extras_failed.is_empty()
                && !page.stats_loading.busy()
                && !page.notes_loading.busy()
                && !page.games_error
                && !page.days_error
        })
    }
}

#[gpui_kit::test]
fn a_player_left_half_read_waits_and_goes_on_where_it_stopped(cx: &mut gpui_kit::TestAppContext) {
    let mut whole = open(cx);
    whole.show(RIVAL);
    whole.app.cx().run_until_parked();
    assert!(whole.nothing_is_loading_or_failed());
    let each_once = asked_about_a_player(&whole);
    whole.leave();
    whole.come_back();
    assert_eq!(
        asked_about_a_player(&whole),
        each_once,
        "a player read whole is not read again"
    );
    drop(whole);

    let mut players = open(cx);
    let crosstable = players.script.hold::<calls::Crosstable>();
    let presence = players.script.hold::<calls::Presence>();
    players.show(RIVAL);
    players.app.cx().run_until_parked();
    let when_left = asked_about_a_player(&players);
    assert!(
        total(&when_left) < total(&each_once),
        "one read is on its way, one is next and the rest wait"
    );
    assert_eq!((crosstable.waiting(), presence.waiting()), (1, 1));
    players.leave();
    assert_eq!(
        (crosstable.waiting(), presence.waiting()),
        (1, 0),
        "the read on its way goes on and the next one gives up its place"
    );
    crosstable.release();
    players.app.cx().run_until_parked();
    assert_eq!(
        asked_about_a_player(&players),
        when_left,
        "nothing more is asked while the page is hidden"
    );
    assert!(
        players.read(|page| page.record.is_some()),
        "the read on its way when the page was left is kept"
    );
    presence.release();
    players.come_back();
    let asked_again = total(&asked_about_a_player(&players)) - total(&each_once);
    assert_eq!(asked_again, 1, "only the read that gave up its place");
    assert!(players.nothing_is_loading_or_failed());
}

#[gpui_kit::test]
fn a_player_left_half_read_is_forgotten_for_the_next_one(cx: &mut gpui_kit::TestAppContext) {
    let mut players = open(cx);
    let crosstable = players.script.hold::<calls::Crosstable>();
    let presence = players.script.hold::<calls::Presence>();
    players.show("First");
    players.app.cx().run_until_parked();
    players.leave();
    crosstable.release();
    presence.release();
    let page = players.page.clone();
    players.app.with_window(|window, cx| {
        PlayersPage::shown(&page, false, window, cx);
        page.update(cx, |page, cx| page.show_player("Second", window, cx));
    });
    players.app.cx().run_until_parked();
    let activity = players.script.calls::<calls::Activity>();
    assert_eq!(activity.len(), 1, "First's unread activity is not asked");
    assert_eq!(activity[0][0].as_str(), Some("Second"));
    assert_eq!(
        players.read(|page| page.username()).as_deref(),
        Some("Second")
    );
    assert!(players.nothing_is_loading_or_failed());
}
