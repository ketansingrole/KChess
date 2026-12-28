use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use gpui_kit::Focusable as _;
use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::calls;
use kchess_contracts::types::{
    Account, AccountStorage, ActivityItem, ActivityKind, AppData, CachedProfile, FollowedRatings,
    FollowedUser, FollowingReport, GameLibraryOverview, GameRecord, Keyed, LichessUser,
    PresenceReport, Reply, TimelineEntry, UserPresence,
};
use kchess_ui_app::fixtures::{account, app_data};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::page::PageView;

use super::{Action, FriendsPage, PRESENCE_EVERY, key};

const ACCOUNT: &str = "alice";
const DANA: &str = "dana";
const ERIN: &str = "erin";
const DAY: f64 = 1_761_600_000_000.0;

#[derive(Clone, Default)]
struct Kept(Arc<Mutex<Vec<Account>>>);

impl Kept {
    fn data(&self) -> AppData {
        app_data(self.0.lock().expect("the accounts").clone())
    }

    fn add(&self, username: &str) {
        let mut kept = self.0.lock().expect("the accounts");
        if !kept.iter().any(|kept| kept.username == username) {
            kept.push(account(username, false));
        }
    }
}

fn profile(username: &str, blitz: i64, played: i64) -> LichessUser {
    serde_json::from_value(serde_json::json!({
        "username": username,
        "perfs": { "blitz": { "rating": blitz, "games": 10 } },
        "playTime": { "total": played, "tv": 0 },
    }))
    .expect("a profile")
}

fn presence(online: bool, playing: bool) -> UserPresence {
    UserPresence {
        online,
        playing,
        signal: None,
        playing_id: None,
    }
}

fn report(names: &[String], online: &[&str], playing: &[&str]) -> PresenceReport {
    PresenceReport {
        users: names
            .iter()
            .map(|name| {
                let lower = name.to_lowercase();
                let plays = playing.contains(&lower.as_str());
                let on = plays || online.contains(&lower.as_str());
                (lower, presence(on, plays))
            })
            .collect(),
        latency_ms: 40,
    }
}

fn kept_on_this_computer() -> Keyed<AccountStorage> {
    Keyed(vec![(
        DANA.into(),
        AccountStorage {
            games: 12,
            bytes: 4096,
            cache_bytes: 512,
        },
    )])
}

fn timeline_entry(player: &str, text: &str, date: f64) -> TimelineEntry {
    TimelineEntry {
        date,
        player: player.into(),
        item: ActivityItem {
            kind: ActivityKind::Games,
            text: kchess_contracts::said::Said::data(text),
            username: None,
            game_id: None,
            rating: None,
        },
    }
}

fn followed(username: &str, already_added: bool, dismissed: bool) -> FollowedUser {
    FollowedUser {
        username: username.into(),
        title: None,
        ratings: FollowedRatings {
            blitz: Some(1700),
            ..Default::default()
        },
        followed_by: vec![ACCOUNT.into()],
        already_added,
        dismissed,
    }
}

fn won_once() -> BTreeMap<String, GameRecord> {
    BTreeMap::from([(
        DANA.to_string(),
        GameRecord {
            total: 1,
            win: 1,
            loss: 0,
            draw: 0,
        },
    )])
}

fn script_core(script: &Script, kept: &Kept) {
    let (reads, follows, imports) = (kept.clone(), kept.clone(), kept.clone());
    let (alerts, removes, syncs, clears) = (kept.clone(), kept.clone(), kept.clone(), kept.clone());
    script
        .on::<calls::LoadData>(move |_| Ok(reads.data()))
        .answer::<calls::Usage>(Default::default())
        .answer::<calls::AccountsStorage>(kept_on_this_computer())
        .answer::<calls::ChesscomAccounts>(Vec::new())
        .answer::<calls::SearchPlayers>(Vec::new())
        .answer::<calls::CachedProfile>(CachedProfile {
            profile: None,
            rating_history: None,
            profile_fetched_at: None,
        })
        .on::<calls::Profiles>(|call| {
            Ok(call
                .usernames
                .into_vec()
                .iter()
                .map(|name| profile(name, 1900, 600))
                .collect())
        })
        .on::<calls::Presence>(|call| Ok(report(call.usernames.as_slice(), &[], &[DANA])))
        .answer::<calls::GameLibraryOverview>(GameLibraryOverview {
            by_account: BTreeMap::new(),
            versus: won_once(),
        })
        .answer::<calls::CachedTimeline>(Vec::new())
        .answer::<calls::Timeline>(vec![
            timeline_entry(DANA, "Played 3 blitz games", DAY),
            timeline_entry(ERIN, "Played 2 rapid games", DAY),
        ])
        .answer::<calls::Following>(FollowingReport {
            users: vec![
                followed("fay", false, false),
                followed("gus", false, true),
                followed(DANA, true, false),
            ],
            problems: Vec::new(),
        })
        .on::<calls::AddAccount>(move |call| {
            follows.add(call.username.as_str());
            Ok(follows.data())
        })
        .on::<calls::AddFriends>(move |call| {
            for name in call.usernames.as_slice() {
                imports.add(name);
            }
            Ok(imports.data())
        })
        .on::<calls::SetGameAlerts>(move |call| {
            for kept in alerts.0.lock().expect("the accounts").iter_mut() {
                if kept.username == call.username.as_str() {
                    kept.game_alerts = call.on;
                }
            }
            Ok(alerts.data())
        })
        .on::<calls::RemoveAccount>(move |call| {
            removes
                .0
                .lock()
                .expect("the accounts")
                .retain(|kept| kept.username != call.username.as_str());
            Ok(removes.data())
        })
        .on::<calls::SyncGames>(move |_| Ok(syncs.data()))
        .on::<calls::ClearAccountData>(move |_| Ok(clears.data()))
        .answer::<calls::SetRelation>(Reply::Done(true));
}

struct Friends {
    driver: PageWindow<FriendsPage>,
    _kept: Kept,
}

impl std::ops::Deref for Friends {
    type Target = PageWindow<FriendsPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Friends {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn open(cx: &mut gpui_kit::TestAppContext, players: &[&str]) -> Friends {
    open_with(cx, players, |_| {})
}

fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    players: &[&str],
    change: impl FnOnce(&mut gpui_kit::App),
) -> Friends {
    let (mut app, script) = Started::scripted(cx);
    let kept = Kept::default();
    kept.0
        .lock()
        .expect("the accounts")
        .push(account(ACCOUNT, true));
    for player in players {
        kept.add(player);
    }
    script_core(&script, &kept);
    app.with_window(|_, cx| {
        change(cx);
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx))
    });
    app.cx().run_until_parked();
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(2000.));
    let mut driver = PageWindow::open(app, script, size, FriendsPage::new);
    driver.show();
    Friends {
        driver,
        _kept: kept,
    }
}

impl Friends {
    fn actions(&mut self) -> Vec<Action> {
        let page = self.page.clone();
        self.app.with_window(|_, cx| page.read(cx).actions(cx))
    }

    fn typed(&mut self) -> String {
        let page = self.page.clone();
        self.app
            .with_window(|_, cx| page.read(cx).input.read(cx).value().to_string())
    }

    fn type_name(&mut self, name: &str) {
        let input = self.read(|page| page.input.clone());
        self.drawn(|window, cx| {
            input.update(cx, |input, cx| input.set_value(name, window, cx));
            input.read(cx).focus_handle(cx).focus(window, cx);
        });
    }

    fn first_visit_with_kept(&mut self, kept: Vec<TimelineEntry>) {
        self.script.answer::<calls::CachedTimeline>(kept);
        self.on_page(|page, _, cx| {
            page.timeline = None;
            page.load_timeline(cx);
        });
        self.settle();
    }

    fn timeline_lines(&mut self) -> Option<usize> {
        self.read(|page| page.timeline.as_ref().map(Vec::len))
    }

    fn online(&mut self, name: &str) -> bool {
        self.read(|page| page.status.get(&key(name)).is_some_and(|seen| seen.online))
    }

    fn names(&mut self, count: usize) -> Vec<String> {
        (0..count)
            .map(|row| self.label(("friend-name", row)).unwrap_or_default())
            .collect()
    }
}

#[gpui_kit::test]
fn a_long_list_of_followed_players_draws_only_the_rows_in_view(cx: &mut gpui_kit::TestAppContext) {
    let names: Vec<String> = (0..150).map(|n| format!("player{n:03}")).collect();
    let players: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut friends = open(cx, &players);
    let drawn = (0..150usize)
        .filter(|row| friends.shows(("friend-name", *row)))
        .count();
    assert!(drawn > 0, "the rows in view are drawn");
    assert!(drawn < 150, "all 150 rows were drawn");
    assert!(!friends.shows(("friend-name", 149usize)));
    friends.on_page(|page, _, _| {
        page.rows.scroll_to(gpui_kit::ListOffset {
            item_ix: 148,
            offset_in_item: gpui_kit::px(0.),
        })
    });
    friends.settle();
    assert!(friends.shows(("friend-name", 149usize)));
}

#[gpui_kit::test]
fn the_timeline_is_read_once_the_network_is_back(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open_with(cx, &[DANA], kchess_ui_app::network::go_offline);
    assert_eq!(friends.script.count::<calls::Timeline>(), 0);
    friends.in_window(|_, cx| {
        let network = cx
            .global::<kchess_ui_app::network::NetworkHandle>()
            .0
            .clone();
        network.update(cx, |network, cx| {
            network.online = true;
            cx.notify();
        });
    });
    friends.settle();
    assert_eq!(friends.script.count::<calls::Timeline>(), 1);
    assert!(!friends.shows("friends-timeline-loading"));
    assert!(friends.read(|page| page.timeline.is_some()));
}

#[gpui_kit::test]
fn a_name_entered_is_followed_and_synced(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[]);
    friends.type_name("carol");
    assert!(friends.actions().contains(&Action::Follow));
    friends.drawn(|window, cx| window.press("enter", cx));
    friends.app.cx().run_until_parked();
    let added = friends.script.calls::<calls::AddAccount>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][0].as_str(), Some("carol"));
    let synced = friends.script.calls::<calls::SyncGames>();
    assert_eq!(synced.last().expect("a sync")[0].as_str(), Some("carol"));
    let relations = friends.script.calls::<calls::SetRelation>();
    assert_eq!(relations.len(), 1);
    assert_eq!(relations[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(relations[0][1].as_str(), Some("carol"));
    assert_eq!(friends.names(1), ["@carol"]);
    assert_eq!(friends.typed(), "", "the name was taken");
    assert!(
        friends
            .script
            .calls::<calls::Presence>()
            .iter()
            .any(|args| args[0].to_string().contains("carol"))
    );
}

#[gpui_kit::test]
fn remove_asks_then_stops_following(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends.click(("friend-more", 0usize));
    friends.click_label("Remove");
    assert_eq!(
        friends.script.count::<calls::RemoveAccount>(),
        0,
        "asked first"
    );
    friends.click("ok");
    let removed = friends.script.calls::<calls::RemoveAccount>();
    assert_eq!(removed.len(), 1);
    assert_eq!(removed[0][0].as_str(), Some(DANA));
    let relations = friends.script.calls::<calls::SetRelation>();
    assert_eq!(
        relations.last().expect("an unfollow")[1].as_str(),
        Some(DANA)
    );
    assert!(!friends.shows(("friend-name", 0usize)));
}

fn profiles_asked(friends: &Friends) -> Vec<serde_json::Value> {
    friends
        .script
        .calls::<calls::Profiles>()
        .into_iter()
        .map(|args| args[0].clone())
        .collect()
}

fn profile_calls(friends: &Friends) -> (usize, usize) {
    (
        friends.script.count::<calls::CachedProfile>(),
        friends.script.count::<calls::Profiles>(),
    )
}

#[gpui_kit::test]
fn a_return_within_five_minutes_asks_for_no_profile_again(cx: &mut gpui_kit::TestAppContext) {
    let names: Vec<String> = (0..60).map(|n| format!("player{n:03}")).collect();
    let players: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut friends = open(cx, &players);
    friends.settle();
    let opened = profile_calls(&friends);
    assert_eq!(
        profiles_asked(&friends).last(),
        Some(&serde_json::json!(names))
    );
    friends.show();
    friends.settle();
    assert_eq!(profile_calls(&friends), opened, "saved reads, requests");
    assert!(!friends.read(|page| page.loading));
}

#[gpui_kit::test]
fn a_return_after_a_failed_request_asks_again(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends
        .script
        .answer::<calls::CachedProfile>(CachedProfile {
            profile: Some(profile(DANA, 1500, 100)),
            rating_history: None,
            profile_fetched_at: Some(0),
        })
        .fail::<calls::Profiles>("Lichess is not answering");
    friends.on_page(|page, _, _| {
        page.profiles.clear();
        page.profiles_asked = None;
    });
    friends.show();
    friends.settle();
    let (_, failed) = profile_calls(&friends);
    assert_eq!(
        friends.read(|page| page.profiles[DANA].played_seconds()),
        Some(100),
        "the saved copy"
    );
    friends
        .script
        .on::<calls::Profiles>(|_| Ok(vec![profile(DANA, 1900, 600)]));
    friends.show();
    friends.settle();
    assert_eq!(profile_calls(&friends).1, failed + 1);
    assert_eq!(
        friends.read(|page| page.profiles[DANA].played_seconds()),
        Some(600)
    );
}

#[gpui_kit::test]
fn a_new_follow_asks_only_for_the_new_profile(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    let opened = friends.script.count::<calls::Profiles>();
    friends.type_name("carol");
    friends.drawn(|window, cx| window.press("enter", cx));
    friends.settle();
    let asked = profiles_asked(&friends);
    assert!(asked.len() > opened, "the new player was asked for");
    for names in &asked[opened..] {
        assert_eq!(names, &serde_json::json!(["carol"]));
    }
}

#[gpui_kit::test]
fn a_return_after_five_minutes_asks_for_every_profile(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA, ERIN]);
    let (saved, asked) = profile_calls(&friends);
    friends.on_page(|page, _, _| {
        page.profiles_asked = page
            .profiles_asked
            .and_then(|asked| asked.checked_sub(super::PROFILES_EVERY));
        assert!(page.profiles_asked.is_some());
    });
    friends.show();
    friends.settle();
    assert_eq!(profile_calls(&friends), (saved + 2, asked + 1));
    assert_eq!(
        profiles_asked(&friends).last(),
        Some(&serde_json::json!([DANA, ERIN]))
    );
}

#[gpui_kit::test]
fn clear_data_asks_then_clears(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends.click(("friend-more", 0usize));
    friends.click_label("Clear data");
    assert_eq!(
        friends.script.count::<calls::ClearAccountData>(),
        0,
        "asked first"
    );
    friends.click("ok");
    let cleared = friends.script.calls::<calls::ClearAccountData>();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0][0].as_str(), Some(DANA));
    assert_eq!(friends.names(1), ["@dana"]);
}

#[gpui_kit::test]
fn import_adds_the_players_ticked(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    friends.click("friends-import");
    assert_eq!(friends.script.count::<calls::Following>(), 1);
    assert!(friends.shows(("import-user", 0usize)));
    assert!(!friends.shows(("import-user", 1usize)));
    assert_eq!(friends.disabled("import-add"), Some(true), "nobody ticked");
    friends.click("import-removed");
    assert!(friends.shows(("import-user", 1usize)), "Gus, shown again");
    friends.click(("import-user", 0usize));
    friends.click("import-add");
    let added = friends.script.calls::<calls::AddFriends>();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0][0], serde_json::json!(["fay"]));
    assert_eq!(friends.script.count::<calls::SyncGames>(), 0);
    assert_eq!(friends.names(2)[1], "@fay");
}

fn leave(friends: &mut Friends) {
    let page = friends.page.clone();
    friends.in_window(move |window, cx| <FriendsPage as PageView>::hidden(&page, window, cx));
}

fn plays(friends: &Friends, player: &'static str) {
    friends
        .script
        .on::<calls::Presence>(move |call| Ok(report(call.usernames.as_slice(), &[], &[player])));
}

#[gpui_kit::test]
fn a_hidden_page_asks_nobody_who_is_online(cx: &mut gpui_kit::TestAppContext) {
    let names: Vec<String> = (0..60).map(|n| format!("player{n:03}")).collect();
    let players: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut friends = open(cx, &players);
    let opened = friends.script.count::<calls::Presence>();
    friends.wait(PRESENCE_EVERY);
    let shown = friends.script.count::<calls::Presence>();
    assert_eq!(shown, opened + 2, "a shown page polls, 50 players a call");
    leave(&mut friends);
    for _ in 0..30 {
        friends.wait(PRESENCE_EVERY);
    }
    assert_eq!(friends.script.count::<calls::Presence>(), shown);
    friends.show();
    assert_eq!(
        friends.script.count::<calls::Presence>(),
        shown + 2,
        "asked at once on return"
    );
    friends.wait(PRESENCE_EVERY);
    assert_eq!(friends.script.count::<calls::Presence>(), shown + 4);
}

#[gpui_kit::test]
fn the_list_keeps_its_order_as_players_come_online(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[ERIN, DANA]);
    assert_eq!(friends.names(2), ["@dana", "@erin"]);
    plays(&friends, ERIN);
    friends.wait(PRESENCE_EVERY);
    assert!(friends.online(ERIN) && !friends.online(DANA));
    assert_eq!(friends.names(2), ["@dana", "@erin"]);
}

#[gpui_kit::test]
fn returning_orders_the_list_by_who_is_online_now(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[ERIN, DANA]);
    assert_eq!(friends.names(2), ["@dana", "@erin"]);
    leave(&mut friends);
    plays(&friends, ERIN);
    friends.show();
    assert_eq!(friends.names(2), ["@erin", "@dana"]);
}

#[gpui_kit::test]
fn a_return_offline_keeps_the_last_known_order(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[ERIN, DANA]);
    leave(&mut friends);
    friends
        .script
        .fail::<calls::Presence>("Lichess is not answering");
    friends.show();
    assert_eq!(friends.names(2), ["@dana", "@erin"]);
    plays(&friends, ERIN);
    friends.wait(PRESENCE_EVERY);
    assert_eq!(friends.names(2), ["@erin", "@dana"], "the first answer");
}

#[gpui_kit::test]
fn the_order_waits_for_every_part_of_a_long_list(cx: &mut gpui_kit::TestAppContext) {
    let names: Vec<String> = (0..60).map(|n| format!("player{n:03}")).collect();
    let players: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut friends = open(cx, &players);
    leave(&mut friends);
    plays(&friends, "player059");
    let hold = friends.script.hold::<calls::Presence>();
    friends.show();
    hold.release_one(0);
    friends.settle();
    hold.release();
    friends.settle();
    assert_eq!(friends.names(1), ["@player059"]);
}

#[gpui_kit::test]
fn sizes_are_known_on_return_and_read_at_once_only_while_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    assert_eq!(stored(&mut friends), Some((12., 4608.)));
    leave(&mut friends);
    let left = friends.script.count::<calls::AccountsStorage>();
    let sync = |friends: &mut Friends| {
        friends.in_window(|window, cx| {
            kchess_ui_app::accounts::handle(cx)
                .update(cx, |accounts, cx| accounts.sync(None, window, cx));
        });
    };
    sync(&mut friends);
    sync(&mut friends);
    assert_eq!(friends.script.count::<calls::AccountsStorage>(), left);
    friends
        .app
        .cx()
        .executor()
        .advance_clock(kchess_ui_app::accounts::MEASURED_UNSEEN_AFTER);
    friends.settle();
    assert_eq!(
        friends.script.count::<calls::AccountsStorage>(),
        left + 1,
        "measured once, unseen, after the last sync"
    );
    let held = friends.script.hold::<calls::AccountsStorage>();
    friends.show();
    assert_eq!(
        stored(&mut friends),
        Some((12., 4608.)),
        "the sizes known stay while they are read again"
    );
    held.release();
    friends.settle();
    let shown = friends.script.count::<calls::AccountsStorage>();
    assert!(shown > left + 1, "read again though no profile is due");
    sync(&mut friends);
    assert!(friends.script.count::<calls::AccountsStorage>() > shown);
}

fn stored(friends: &mut Friends) -> Option<(f64, f64)> {
    friends.read_with(|_, cx| kchess_ui_app::accounts::handle(cx).read(cx).stored(DANA))
}

#[gpui_kit::test]
fn a_delete_updates_the_sizes_on_screen(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    assert_eq!(stored(&mut friends), Some((12., 4608.)));
    friends
        .script
        .answer::<calls::AccountsStorage>(Keyed(Vec::new()));
    friends.click(("friend-more", 0usize));
    friends.click_label("Clear data");
    assert_eq!(stored(&mut friends), Some((12., 4608.)), "not cleared yet");
    friends.click("ok");
    assert_eq!(stored(&mut friends), Some((0., 0.)));
}

#[gpui_kit::test]
fn a_player_who_comes_online_stays_online(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[ERIN, DANA]);
    let hold = friends.script.hold::<calls::Presence>();
    friends.wait(PRESENCE_EVERY);
    plays(&friends, ERIN);
    friends.wait(PRESENCE_EVERY);
    assert_eq!(hold.held(), 2);
    hold.release_one(1);
    friends.settle();
    assert!(friends.online(ERIN));
    hold.release();
    friends.settle();
    assert!(friends.online(ERIN), "the earlier poll came last");
}

#[gpui_kit::test]
fn an_earlier_record_does_not_cover_a_later_one(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    let hold = friends.script.hold::<calls::GameLibraryOverview>();
    friends.on_page(|page, _, cx| page.load_versus(cx));
    let mut won_twice = won_once();
    won_twice.entry(DANA.into()).and_modify(|record| {
        record.total = 2;
        record.win = 2;
    });
    friends
        .script
        .answer::<calls::GameLibraryOverview>(GameLibraryOverview {
            by_account: BTreeMap::new(),
            versus: won_twice,
        });
    friends.on_page(|page, _, cx| page.load_versus(cx));
    assert_eq!(hold.held(), 2);
    hold.release_one(1);
    friends.settle();
    hold.release();
    friends.settle();
    assert_eq!(
        friends.read(|page| page.versus.get(&key(DANA)).map(|record| record.win)),
        Some(2)
    );
}

#[gpui_kit::test]
fn the_spinner_shows_until_the_latest_profile_read_ends(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    assert!(!friends.read(|page| page.loading));
    friends.on_page(|page, _, _| page.profiles_asked = None);
    let hold = friends.script.hold::<calls::Profiles>();
    for _ in 0..2 {
        friends.on_page(|page, _, cx| page.load_profiles(cx));
        friends.settle();
    }
    assert_eq!(hold.held(), 2);
    hold.release_one(0);
    friends.settle();
    assert!(friends.read(|page| page.loading));
    hold.release();
    friends.settle();
    assert!(!friends.read(|page| page.loading));
}

#[gpui_kit::test]
fn a_failed_timeline_can_be_tried_again(cx: &mut gpui_kit::TestAppContext) {
    const RETRY: &str = "friends-timeline-retry";
    let mut friends = open(cx, &[DANA]);
    friends
        .script
        .fail::<calls::Timeline>("Lichess is not answering");
    friends.on_page(|page, _, cx| page.load_timeline(cx));
    friends.settle();
    let height = friends.drawn(|window, _| f32::from(window.find(RETRY).bounds().size.height));
    assert!(height >= 24., "{height}");
    friends
        .script
        .answer::<calls::Timeline>(vec![timeline_entry(ERIN, "Played 2 rapid games", DAY)]);
    friends.click(RETRY);
    assert!(!friends.shows(RETRY));
    assert_eq!(
        friends.read(|page| page.timeline.as_ref().map(Vec::len)),
        Some(1)
    );
}

fn one_kept_line() -> Vec<TimelineEntry> {
    vec![timeline_entry(ERIN, "Played 1 rapid game", DAY)]
}

#[gpui_kit::test]
fn the_kept_timeline_shows_as_refreshing_until_lichess_answers(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA, ERIN]);
    assert!(!friends.shows("friends-timeline-refreshing"));
    let fresh = friends.script.hold::<calls::Timeline>();
    friends.first_visit_with_kept(one_kept_line());
    assert_eq!(friends.timeline_lines(), Some(1));
    assert!(friends.shows("friends-timeline-refreshing"));
    assert!(!friends.shows("friends-timeline-loading"));
    fresh.release();
    friends.settle();
    assert_eq!(friends.timeline_lines(), Some(2));
    assert!(!friends.shows("friends-timeline-refreshing"));
}

#[gpui_kit::test]
fn a_kept_timeline_read_late_does_not_cover_lichess_answer(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA, ERIN]);
    let late = friends.script.hold::<calls::CachedTimeline>();
    friends.first_visit_with_kept(one_kept_line());
    assert_eq!(friends.timeline_lines(), Some(2));
    late.release();
    friends.settle();
    assert_eq!(friends.timeline_lines(), Some(2));
}

#[gpui_kit::test]
fn a_timeline_never_kept_is_loading_and_not_empty(cx: &mut gpui_kit::TestAppContext) {
    let mut friends = open(cx, &[DANA]);
    let fresh = friends.script.hold::<calls::Timeline>();
    friends.first_visit_with_kept(Vec::new());
    assert_eq!(fresh.waiting(), 1);
    assert!(friends.shows("friends-timeline-loading"));
    assert!(!friends.shows("friends-timeline-refreshing"));
}

#[gpui_kit::test]
fn a_refresh_that_fails_says_so_and_tries_again_over_the_kept_timeline(
    cx: &mut gpui_kit::TestAppContext,
) {
    const RETRY: &str = "friends-timeline-retry";
    let mut friends = open(cx, &[DANA]);
    friends
        .script
        .fail::<calls::Timeline>("Lichess is not answering");
    friends.first_visit_with_kept(one_kept_line());
    assert!(friends.shows(RETRY));
    assert!(!friends.shows("friends-timeline-refreshing"));
    let fresh = friends.script.hold::<calls::Timeline>();
    friends.click(RETRY);
    assert_eq!(fresh.waiting(), 1);
    assert!(!friends.shows(RETRY));
    assert_eq!(friends.timeline_lines(), Some(1));
    assert!(friends.shows("friends-timeline-refreshing"));
}
