use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::ErrorKind;
use kchess_contracts::calls;
use kchess_contracts::types::TournamentSystem;
use kchess_contracts::types::{
    BulkPairing, Reply, TeamStanding, TournamentDetail, TournamentList, TournamentStanding,
    TournamentSummary,
};
use kchess_ui_app::fixtures::{hold_accounts, signed_in};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use serde_json::{Value, json};

use super::TournamentsPage;

const ACCOUNT: &str = "alice";
const SECOND: &str = "bob";
const ARENA: &str = "arena001";
const LATER: &str = "arena002";
const DONE: &str = "done0001";
const BATTLE: &str = "battle01";
const SWISS: &str = "swiss001";

fn now() -> i64 {
    kchess_games::now_ms()
}

fn summary(id: &str, system: &str, name: &str, status: &str) -> Value {
    json!({
        "id": id, "system": system, "name": name, "status": status,
        "variant": "standard", "variantName": "Standard", "rated": true,
        "clock": { "limit": 600, "increment": 5 }, "minutes": 90, "nbPlayers": 12,
        "startsAt": now() - 50 * 60_000, "playable": true, "perf": "rapid",
    })
}

fn list(leader: bool) -> TournamentList {
    let mut later = summary(LATER, "arena", "Hourly Bullet", "created");
    later["startsAt"] = json!(now() + 60 * 60_000);
    later["playable"] = json!(false);
    later["clock"] = json!({ "limit": 60, "increment": 0 });
    let mut swiss = summary(SWISS, "swiss", "Club Swiss", "started");
    swiss["team"] = json!({ "id": "kc-club", "name": "KChess Club" });
    let mut list = json!({
        "arenas": [summary(ARENA, "arena", "Rapid Arena", "started"), later],
        "swiss": [swiss],
        "problems": [],
    });
    if leader {
        list["ledTeams"] = json!([{ "id": "kc-club", "name": "KChess Club" }]);
    }
    serde_json::from_value(list).expect("a list")
}

fn detail(id: &str) -> TournamentDetail {
    let mut detail = match id {
        DONE => {
            let mut done = summary(DONE, "arena", "Finished Arena", "finished");
            done["nbPlayers"] = json!(30);
            done
        }
        BATTLE => {
            let mut battle = summary(BATTLE, "arena", "Club Battle", "created");
            battle["createdBy"] = json!(ACCOUNT);
            battle["startsAt"] = json!(now() + 2 * 3_600_000);
            battle["teamBattle"] = json!({
                "teams": [
                    { "id": "kc-club", "name": "KChess Club" },
                    { "id": "kc-rivals", "name": "Rivals" },
                ],
                "nbLeaders": 5,
                "joinWith": ["kc-club", "kc-rivals"],
            });
            battle
        }
        SWISS => {
            let mut swiss = summary(SWISS, "swiss", "Club Swiss", "started");
            swiss["createdBy"] = json!(ACCOUNT);
            swiss
        }
        "late0001" => summary(id, "arena", "Late Arena", "started"),
        "second01" => summary(id, "arena", "Second Arena", "started"),
        id => summary(id, "arena", "Rapid Arena", "started"),
    };
    detail["standing"] = json!([{ "rank": 1, "name": "Leader1", "score": 9 }]);
    serde_json::from_value(detail).expect("a tournament")
}

fn joined(id: &str, game: Option<&str>) -> TournamentDetail {
    let mut joined = detail(id);
    joined.me = Some(kchess_contracts::types::TournamentMe {
        rank: None,
        withdraw: false,
        game_id: game.map(str::to_string),
    });
    joined
}

fn results(nb: u64) -> Vec<TournamentStanding> {
    (1..=nb.min(30))
        .map(|rank| {
            serde_json::from_value(json!({
                "rank": rank, "name": format!("Finisher{rank}"), "score": 40 - rank,
            }))
            .expect("a place")
        })
        .collect()
}

fn battle_teams() -> Vec<TeamStanding> {
    serde_json::from_value(json!([
        { "rank": 1, "id": "kc-club", "score": 30, "players": [{ "name": "Member01" }] },
        { "rank": 2, "id": "kc-rivals", "score": 12, "players": [] },
    ]))
    .expect("the teams")
}

fn created(id: &str, system: &str, name: &str) -> TournamentSummary {
    serde_json::from_value(summary(id, system, name, "created")).expect("an event")
}

fn pending_pairing() -> BulkPairing {
    let later = now() + 3_600_000;
    serde_json::from_value(json!({
        "id": "BulkLate", "games": [{ "id": "kcLateG0", "white": ACCOUNT, "black": SECOND }],
        "variant": "standard", "clock": { "limit": 600, "increment": 0 }, "rated": false,
        "pairAt": later, "scheduledAt": later,
    }))
    .expect("a pairing")
}

fn script_lichess(script: &Script, leader: bool) {
    script
        .answer::<calls::Tournaments>(list(leader))
        .answer::<calls::JoinedTournaments>(Vec::new())
        .on::<calls::Tournament>(|call| Ok(detail(call.id.as_str())))
        .on::<calls::TournamentResults>(|call| Ok(results(call.nb.map_or(100, |nb| nb.get()))))
        .answer::<calls::TournamentTeams>(battle_teams())
        .answer::<calls::JoinTournament>(Reply::Done(true))
        .answer::<calls::LeaveTournament>(Reply::Done(true))
        .answer::<calls::TerminateTournament>(Reply::Done(true))
        .on::<calls::CreateTournament>(|call| {
            let name = call.arena.name.clone().unwrap_or_default();
            Ok(Reply::Done(created("new00001", "arena", &name)))
        })
        .on::<calls::UpdateTournament>(|call| {
            Ok(Reply::Done(created(call.id.as_str(), "arena", "Edited")))
        })
        .on::<calls::CreateSwiss>(|call| {
            let name = call.swiss.name.clone().unwrap_or_default();
            Ok(Reply::Done(created("newswis1", "swiss", &name)))
        })
        .answer::<calls::BulkPairings>(Reply::Done(vec![pending_pairing()]))
        .on::<calls::CreateBulkPairing>(|_| Ok(Reply::Done(pending_pairing())))
        .answer::<calls::CancelBulkPairing>(Reply::Done(true));
}

struct Tournaments(PageWindow<TournamentsPage>);

impl std::ops::Deref for Tournaments {
    type Target = PageWindow<TournamentsPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Tournaments {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn open(cx: &mut gpui_kit::TestAppContext, accounts: &[&str], leader: bool) -> Tournaments {
    open_with(cx, accounts, leader, |_| {})
}

fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    accounts: &[&str],
    leader: bool,
    change: impl FnOnce(&Script),
) -> Tournaments {
    let (mut app, script) = Started::scripted(cx);
    script_lichess(&script, leader);
    change(&script);
    app.cx().run_until_parked();
    if !accounts.is_empty() {
        app.with_window(|_, cx| hold_accounts(signed_in(accounts), cx));
    }
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(3000.));
    let mut tournaments =
        Tournaments(PageWindow::open(app, script, size, TournamentsPage::new).with_next_frame());
    tournaments.on_page(|page, _, cx| page.shown(cx));
    tournaments.draw_at_the_schedules_measured_width();
    tournaments
}

impl Tournaments {
    fn draw_at_the_schedules_measured_width(&mut self) {
        self.drawn(|_, _| ());
        self.drawn(|_, _| ());
    }

    fn fill_in(&mut self, label: &str, text: &str) {
        self.click_label(label);
        self.press("secondary-a");
        self.type_text(text);
    }

    fn dialog_open(&mut self) -> bool {
        self.in_window(|window, cx| window.has_active_dialog(cx))
    }

    fn notifications(&mut self) -> usize {
        self.in_window(|window, cx| window.notifications(cx).len())
    }

    fn after_animations(&mut self) {
        self.wait(std::time::Duration::from_secs(1));
    }

    fn open_event(&mut self, system: TournamentSystem, id: &str) {
        self.on_page(|page, _, cx| page.show_event(system, id, cx));
    }

    fn shown_name(&mut self) -> Option<String> {
        self.read(|page| {
            let detail = page.open.as_ref()?.detail.as_ref()?;
            Some(detail.summary.name.clone())
        })
    }

    fn focus_page(&mut self) {
        let page = self.page.clone();
        self.drawn(|window, cx| page.read(cx).focus.clone().focus(window, cx));
    }
}

#[gpui_kit::test]
fn the_entry_code_joins_and_pause_leaves(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event(TournamentSystem::Arena, ARENA);
    page.click_label("Tournament entry code");
    page.type_text("open-sesame");
    page.press("escape");
    assert!(page.shows("tournament-join"));
    page.script
        .on::<calls::Tournament>(|call| Ok(joined(call.id.as_str(), None)));
    page.press("enter");
    let joins = page.script.calls::<calls::JoinTournament>();
    assert_eq!(joins.len(), 1);
    assert_eq!(joins[0][1].as_str(), Some(ARENA));
    assert_eq!(joins[0][2].as_str(), Some(ACCOUNT));
    assert_eq!(joins[0][3].as_str(), Some("open-sesame"));
    assert!(
        joins[0][4].is_null(),
        "no team for an arena that is no battle"
    );
    assert_eq!(page.label("tournament-leave").as_deref(), Some("Pause"));
    page.script
        .on::<calls::Tournament>(|call| Ok(detail(call.id.as_str())));
    page.click("tournament-leave");
    let leaves = page.script.calls::<calls::LeaveTournament>();
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0][1].as_str(), Some(ARENA));
    assert!(page.shows("tournament-join"));
}

#[gpui_kit::test]
fn an_organiser_edits_and_cancels_their_arena(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event(TournamentSystem::Arena, ARENA);
    assert!(!page.shows("tournaments:edit"));
    assert!(!page.shows("tournaments:end"));
    page.open_event(TournamentSystem::Arena, BATTLE);
    page.click("tournaments:edit");
    page.fill_in("Name", "Renamed Club");
    page.click(("arena-form", 2usize));
    let edits = page.script.calls::<calls::UpdateTournament>();
    assert_eq!(edits.len(), 1);
    assert_eq!(edits[0][1].as_str(), Some(BATTLE));
    assert_eq!(edits[0][2]["name"].as_str(), Some("Renamed Club"));
    page.click("tournaments:end");
    assert_eq!(
        page.script.count::<calls::TerminateTournament>(),
        0,
        "asked first"
    );
    page.click("ok");
    let ends = page.script.calls::<calls::TerminateTournament>();
    assert_eq!(ends.len(), 1);
    assert_eq!(ends[0][1].as_str(), Some(BATTLE));
}

#[gpui_kit::test]
fn bulk_pairings_cancel_and_schedule(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT, SECOND], false);
    page.click("tournaments-pairings");
    assert_eq!(
        page.script.calls::<calls::BulkPairings>()[0][0].as_str(),
        Some(ACCOUNT)
    );
    page.click(("bulk-cancel", 0usize));
    assert_eq!(
        page.script.count::<calls::CancelBulkPairing>(),
        0,
        "asked first"
    );
    page.click("ok");
    let cancels = page.script.calls::<calls::CancelBulkPairing>();
    assert_eq!(cancels.len(), 1);
    assert_eq!(cancels[0][1].as_str(), Some("BulkLate"));
    page.click("bulk-new");
    page.click("bulk-rule-noAbort");
    page.click("bulk-schedule");
    let made = page.script.calls::<calls::CreateBulkPairing>();
    assert_eq!(made.len(), 1);
    let pairing = &made[0][1];
    assert_eq!(
        pairing["pairs"],
        json!([{ "white": ACCOUNT, "black": SECOND }])
    );
    assert_eq!(pairing["rules"], json!(["noAbort"]));
    assert!(!page.shows("bulk-schedule"), "back to the list");
    assert!(page.shows(("bulk-cancel", 0usize)));
}

#[gpui_kit::test]
fn scrolling_the_schedule_keeps_the_legend_in_place(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{ScrollDelta, point, px, size};
    let mut page = open(cx, &[ACCOUNT], false);
    page.reopen(Some(size(px(1200.), px(280.))), TournamentsPage::new);
    page.on_page(|page, _, cx| page.shown(cx));
    page.draw_at_the_schedules_measured_width();
    let positions = |window: &gpui_kit::Window| {
        let legend = window.try_find("tournaments-legend").expect("legend");
        let schedule = window.try_find("arena-schedule").expect("schedule");
        (legend.bounds().top(), schedule.bounds().top())
    };
    let before = page.drawn(|window, cx| {
        let before = positions(window);
        window.scroll(
            "arena-schedule",
            ScrollDelta::Pixels(point(px(0.), px(-32.))),
            cx,
        );
        before
    });
    let after = page.drawn(|window, _| positions(window));
    assert_eq!(after.0, before.0);
    assert!(after.1 < before.1);
}

#[gpui_kit::test]
fn forward_restores_the_event_and_its_system(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::page::PageView as _;
    let mut tournaments = open(cx, &[ACCOUNT], false);
    tournaments.open_event(TournamentSystem::Swiss, SWISS);
    tournaments.on_page(|page, window, cx| {
        page.step(-1, window, cx);
        assert!(page.open.is_none());
        page.step(1, window, cx);
        let event = page.open.as_ref().expect("restored tournament");
        assert_eq!(event.id, SWISS);
        assert_eq!(event.system, TournamentSystem::Swiss);
    });
}

#[gpui_kit::test]
fn the_schedule_lists_the_arenas_and_the_teams_swiss_events(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    assert_eq!(accounts_asked(&page), ["", ACCOUNT]);
    assert!(page.shows("tournaments-legend"));
    let bars: Vec<String> = (1..=2usize)
        .filter_map(|index| page.label(("arena", index)))
        .collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    assert!(
        bars.iter()
            .any(|bar| bar.starts_with("Rapid Arena, 10+5 rated")),
        "{bars:?}"
    );
    assert!(
        bars.iter()
            .any(|bar| bar.starts_with("Hourly Bullet") && bar.ends_with("watch only in KChess")),
        "{bars:?}"
    );
    assert!(
        page.label(("swiss-event", 0usize))
            .is_some_and(|row| row.starts_with("Club Swiss"))
    );

    assert_eq!(page.selected(("tournaments-filter", 1usize)), Some(true));
    page.click(("tournaments-filter", 0usize));
    assert_eq!(page.selected(("tournaments-filter", 0usize)), Some(true));
    assert_eq!(page.selected(("tournaments-filter", 1usize)), Some(false));
    assert!(
        page.label(("arena", 1usize))
            .is_some_and(|bar| bar.starts_with("Rapid Arena"))
    );
    assert!(!page.shows(("arena", 2usize)));

    assert!(!page.shows("tournaments-create-swiss"));
    assert!(!page.shows("tournaments-pairings"));
}

fn accounts_asked(page: &Tournaments) -> Vec<String> {
    page.script
        .calls::<calls::Tournaments>()
        .iter()
        .map(|args| args[0].as_str().unwrap_or_default().to_string())
        .collect()
}

fn public_list() -> TournamentList {
    let mut public = list(false);
    public.swiss.clear();
    public
}

fn answer_each(script: &Script, public_fails: bool, teams_fail: bool) {
    script.on::<calls::Tournaments>(move |call| {
        let public = call.account.as_str().is_empty();
        if if public { public_fails } else { teams_fail } {
            return Err(kchess_contracts::CoreError::new(
                kchess_contracts::said::Said::data("Lichess could not be reached."),
            ));
        }
        Ok(if public { public_list() } else { list(true) })
    });
}

fn open_holding(
    cx: &mut gpui_kit::TestAppContext,
    public_fails: bool,
    teams_fail: bool,
) -> (Tournaments, kchess_ui_app::scripted::Hold) {
    let mut held = None;
    let page = open_with(cx, &[ACCOUNT], false, |script| {
        answer_each(script, public_fails, teams_fail);
        held = Some(script.hold::<calls::Tournaments>());
    });
    (page, held.expect("the held answers"))
}

#[gpui_kit::test]
fn the_public_arenas_show_while_the_teams_events_load(cx: &mut gpui_kit::TestAppContext) {
    let (mut page, held) = open_holding(cx, false, false);
    assert_eq!(accounts_asked(&page), [""]);
    assert!(page.shows("tournaments-loading"));
    held.release_one(0);
    page.settle();
    assert_eq!(accounts_asked(&page), ["", ACCOUNT]);
    assert!(page.shows(("arena", 1usize)));
    assert!(!page.shows(("swiss-event", 0usize)));
    assert!(!page.shows("tournaments-create-swiss"));
    assert!(page.read(|page| page.loading.busy()), "still loading");
    assert!(!page.enabled("tournaments-refresh"));
    held.release();
    page.settle();
    assert!(page.shows(("swiss-event", 0usize)));
    assert!(page.shows("tournaments-create-swiss"));
    assert!(!page.read(|page| page.loading.busy()));
}

#[gpui_kit::test]
fn a_failed_read_of_the_teams_events_keeps_the_public_arenas(cx: &mut gpui_kit::TestAppContext) {
    let (mut page, held) = open_holding(cx, false, true);
    held.release();
    page.settle();
    assert!(page.shows(("arena", 1usize)));
    assert!(page.read(|page| page.loading.error()).is_some());
    assert!(!page.read(|page| page.loading.busy()));
}

#[gpui_kit::test]
fn a_failed_read_of_the_public_arenas_says_so_and_still_reads_the_full_list(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut page, held) = open_holding(cx, true, false);
    held.release_one(0);
    page.settle();
    assert_eq!(accounts_asked(&page), ["", ACCOUNT]);
    assert!(page.shows("tournaments-error"));
    assert!(!page.enabled("tournaments-try-again"), "still trying");
    held.release();
    page.settle();
    assert!(!page.shows("tournaments-error"));
    assert!(page.read(|page| page.loading.error()).is_none());
    assert!(page.shows(("swiss-event", 0usize)));
}

#[gpui_kit::test]
fn a_later_refresh_drops_the_first_openings_answers(cx: &mut gpui_kit::TestAppContext) {
    let (mut page, held) = open_holding(cx, false, false);
    page.on_page(|page, _, cx| page.refresh(cx));
    held.release_one(0);
    page.settle();
    assert_eq!(
        accounts_asked(&page),
        ["", ""],
        "the dropped answer asks nothing"
    );
    assert!(page.shows("tournaments-loading"));
    held.release();
    page.settle();
    assert_eq!(accounts_asked(&page), ["", "", ACCOUNT]);
    assert!(page.shows(("swiss-event", 0usize)));
}

#[gpui_kit::test]
fn the_arena_schedule_opens_on_now(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    let offset = |page: &mut Tournaments| page.read(|page| page.schedule.offset().x);
    assert!(
        offset(&mut page) < gpui_kit::px(0.),
        "the schedule opened at its start"
    );
    page.update(|page, _, cx| {
        page.schedule
            .set_offset(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)));
        cx.notify();
    });
    page.drawn(|_, _| ());
    assert_eq!(offset(&mut page), gpui_kit::px(0.));
}

#[gpui_kit::test]
fn a_list_that_cannot_load_can_be_asked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], false, |script| {
        script.fail::<calls::Tournaments>("Lichess could not be reached.");
    });
    assert!(page.shows("tournaments-error"));
    assert!(!page.shows("tournaments-legend"));
    assert!(!page.shows("tournaments-refresh"));
    page.click("tournaments-try-again");
    assert_eq!(page.script.count::<calls::Tournaments>(), 2);
    assert!(page.shows("tournaments-error"));
    page.script.answer::<calls::Tournaments>(list(false));
    page.click("tournaments-try-again");
    assert!(!page.shows("tournaments-error"));
    assert!(page.shows("tournaments-refresh"));
    assert!(page.shows(("arena", 1usize)));
}

#[gpui_kit::test]
fn creating_an_arena_asks_for_an_account_and_can_be_declined(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    page.click("tournaments-create");
    assert!(page.shows("ok"));
    page.click("cancel");
    assert!(!page.shows("ok"));
    assert!(page.shows("tournaments-create"));
    assert_eq!(page.script.count::<calls::CreateTournament>(), 0);
}

#[gpui_kit::test]
fn an_arena_opens_from_the_schedule_and_escape_goes_back(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    let rapid = (1..=2usize)
        .find(|index| {
            page.label(("arena", *index))
                .is_some_and(|bar| bar.starts_with("Rapid Arena"))
        })
        .expect("the rapid arena's bar");
    page.click(("arena", rapid));
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some("arena"));
    assert_eq!(asked[0][1].as_str(), Some(ARENA));
    assert_eq!(page.label(("standing", 0usize)).as_deref(), Some("Leader1"));
    assert!(page.shows("tournament-join"));
    page.focus_page();
    page.press("escape");
    assert!(!page.shows("tournament-join"));
    assert!(page.shows(("tournaments-filter", 0usize)));
    page.open_event(TournamentSystem::Arena, ARENA);
    page.step_back();
    assert!(page.shows(("tournaments-filter", 0usize)));
}

#[gpui_kit::test]
fn the_entry_code_shows_and_hides(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event(TournamentSystem::Arena, ARENA);
    let role = |page: &mut Tournaments| {
        page.drawn(|window, _| window.find_by_label("Tournament entry code").role())
    };
    assert_eq!(role(&mut page), Some(gpui_kit::Role::PasswordInput));
    let height = page.drawn(|window, _| {
        f32::from(
            window
                .find_by_label("Show tournament entry code")
                .bounds()
                .size
                .height,
        )
    });
    assert!(height >= 24., "{height}");
    page.click_label("Show tournament entry code");
    assert_eq!(role(&mut page), Some(gpui_kit::Role::TextInput));
    page.click_label("Hide tournament entry code");
    assert_eq!(role(&mut page), Some(gpui_kit::Role::PasswordInput));
}

#[gpui_kit::test]
fn your_game_and_the_top_game_open_by_links(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script.on::<calls::Tournament>(|call| {
        let mut detail = joined(call.id.as_str(), Some("game0001"));
        detail.extras.featured = Some(
            serde_json::from_value(json!({
                "id": "feat0001",
                "fen": "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
                "orientation": "white", "lastMove": "e2e4",
                "white": { "name": "Ann", "rating": 2000 },
                "black": { "name": "Ben", "rating": 1990 },
            }))
            .expect("a top game"),
        );
        Ok(detail)
    });
    page.open_event(TournamentSystem::Arena, ARENA);
    page.click("tournament-game");
    page.click("featured-board");
    assert_eq!(
        page.opened(),
        [
            format!("Online:{:?}", Link::OnlineGame("game0001".into())),
            format!("Watch:{:?}", Link::WatchGame("feat0001".into())),
        ]
    );
}

#[gpui_kit::test]
fn a_team_battle_shows_its_teams_and_joins_with_the_chosen_one(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event(TournamentSystem::Arena, BATTLE);
    assert_eq!(page.label(("team", 0usize)).as_deref(), Some("KChess Club"));
    assert_eq!(page.label(("team", 1usize)).as_deref(), Some("Rivals"));
    assert_eq!(
        page.label(("tournament-battle-team", 1usize)).as_deref(),
        Some("Rivals")
    );
    page.click(("tournament-battle-team", 1usize));
    page.click("tournament-join");
    let joins = page.script.calls::<calls::JoinTournament>();
    assert_eq!(joins.len(), 1);
    assert_eq!(joins[0][4].as_str(), Some("kc-rivals"));
}

#[gpui_kit::test]
fn a_finished_arena_shows_its_results_by_page(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    page.open_event(TournamentSystem::Arena, DONE);
    assert_eq!(
        page.label(("standing", 0usize)).as_deref(),
        Some("Finisher1")
    );
    assert_eq!(
        page.label(("standing", 24usize)).as_deref(),
        Some("Finisher25")
    );
    assert!(!page.shows(("standing", 25usize)));
    assert!(
        !page.shows("tournament-join"),
        "a finished arena is not joined"
    );
    page.click("standings-page-2");
    assert_eq!(
        page.label(("standing", 0usize)).as_deref(),
        Some("Finisher26")
    );
    assert_eq!(
        page.label(("standing", 4usize)).as_deref(),
        Some("Finisher30")
    );
    assert!(!page.shows(("standing", 5usize)));
    let asked: Vec<_> = page
        .script
        .calls::<calls::TournamentResults>()
        .iter()
        .map(|args| args[1].as_u64())
        .collect();
    assert_eq!(asked, [Some(25), Some(50)]);
    page.on_page(|page, _, cx| page.go_to_page(1, cx));
    page.settle();
    assert_eq!(
        page.script.count::<calls::TournamentResults>(),
        2,
        "the first page is read from the rows already held"
    );
    assert!(page.shows(("standing", 24usize)));
    assert!(!page.shows(("standing", 25usize)));
}

#[gpui_kit::test]
fn results_that_fail_can_be_asked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    page.script
        .fail::<calls::TournamentResults>("Lichess could not be reached.");
    page.open_event(TournamentSystem::Arena, DONE);
    assert!(page.shows("tournament-results-retry"));
    assert!(!page.shows(("standing", 0usize)));
    page.script
        .on::<calls::TournamentResults>(|call| Ok(results(call.nb.map_or(100, |nb| nb.get()))));
    page.click("tournament-results-retry");
    assert!(!page.shows("tournament-results-retry"));
    assert_eq!(
        page.label(("standing", 0usize)).as_deref(),
        Some("Finisher1")
    );
}

#[gpui_kit::test]
fn an_event_that_fails_to_load_says_why(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script
        .fail::<calls::Tournament>("Lichess could not be reached.");
    page.open_event(TournamentSystem::Arena, ARENA);
    let error = page.read(|page| page.open.as_ref().and_then(|open| open.error.clone()));
    assert!(error.is_some());
    assert!(!page.shows("tournament-event-loading"));
    assert!(!page.shows("tournament-join"));
    assert!(page.read_with(|page, cx| kchess_ui_nav::page::PageView::can_step(page, -1, cx)));
}

#[gpui_kit::test]
fn a_late_reply_for_another_tournament_is_not_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    let held = page.script.hold::<calls::Tournament>();
    page.open_event(TournamentSystem::Arena, "late0001");
    page.open_event(TournamentSystem::Arena, "second01");
    assert_eq!(held.held(), 2);
    held.release_one(0);
    page.drawn(|_, _| ());
    assert_eq!(
        page.shown_name(),
        None,
        "the first arena shown as the second"
    );
    held.release();
    page.drawn(|_, _| ());
    assert_eq!(page.shown_name().as_deref(), Some("Second Arena"));
}

#[gpui_kit::test]
fn a_link_to_a_tournament_opens_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.drawn(|window, cx| {
        let link = Link::Tournament {
            system: TournamentSystem::Swiss,
            id: SWISS.into(),
        };
        kchess_ui_nav::link::follow(link, window, cx)
    });
    page.drawn(|_, _| ());
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0][0].as_str(), Some("swiss"));
    assert_eq!(asked[0][1].as_str(), Some(SWISS));
    assert_eq!(page.shown_name().as_deref(), Some("Club Swiss"));

    assert!(page.shows("tournaments:edit"));
    assert!(page.shows("tournaments:next-round"));
}

#[gpui_kit::test]
fn a_link_to_a_tournament_by_id_opens_it_as_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    for id in [SWISS, ARENA] {
        page.drawn(|window, cx| {
            kchess_ui_nav::link::follow(Link::TournamentById(id.into()), window, cx)
        });
        page.drawn(|_, _| ());
    }
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0][0].as_str(), Some("swiss"));
    assert_eq!(asked[0][1].as_str(), Some(SWISS));
    assert_eq!(asked[1][0].as_str(), Some("arena"));
    assert_eq!(asked[1][1].as_str(), Some(ARENA));
    assert_eq!(page.shown_name().as_deref(), Some("Rapid Arena"));
}

#[gpui_kit::test]
fn create_arena_makes_one_and_shows_it(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.click("tournaments-create");
    page.fill_in("Name", "Thursday Arena");
    page.click(("arena-form", 2usize));
    let made = page.script.calls::<calls::CreateTournament>();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(made[0][1]["name"].as_str(), Some("Thursday Arena"));
    assert!(!page.shows(("arena-form", 2usize)), "the dialog closed");
    assert_eq!(
        accounts_asked(&page),
        ["", ACCOUNT, ACCOUNT],
        "a list already shown is refreshed in one call"
    );
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(
        asked.last().expect("the new arena")[1].as_str(),
        Some("new00001")
    );
}

#[gpui_kit::test]
fn an_edited_swiss_event_keeps_a_clock_and_rounds_the_form_does_not_list(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script.on::<calls::Tournament>(|call| {
        let mut event = summary(call.id.as_str(), "swiss", "Club Swiss", "created");
        event["createdBy"] = json!(ACCOUNT);
        event["startsAt"] = json!(now() + 2 * 3_600_000);
        event["clock"] = json!({ "limit": 300, "increment": 7 });
        event["nbRounds"] = json!(16);
        event["standing"] = json!([]);
        Ok(serde_json::from_value(event).expect("a tournament"))
    });
    page.script
        .answer::<calls::UpdateSwiss>(Reply::Done(created(SWISS, "swiss", "Renamed Swiss")));
    page.open_event(TournamentSystem::Swiss, SWISS);
    page.click("tournaments:edit");
    page.fill_in("Name", "Renamed Swiss");
    page.click(("swiss", 2usize));
    let edits = page.script.calls::<calls::UpdateSwiss>();
    assert_eq!(edits.len(), 1);
    let sent = &edits[0][2];
    assert_eq!(
        (
            &sent["name"],
            &sent["clockLimit"],
            &sent["clockIncrement"],
            &sent["nbRounds"]
        ),
        (&json!("Renamed Swiss"), &json!(300), &json!(7), &json!(16))
    );
}

#[gpui_kit::test]
fn create_swiss_makes_one_for_the_team_led(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], true);
    assert!(page.shows(("swiss-event", 0usize)));
    page.click("tournaments-create-swiss");
    page.fill_in("Name", "Thursday Swiss");
    page.click(("swiss", 2usize));
    let made = page.script.calls::<calls::CreateSwiss>();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(made[0][1].as_str(), Some("kc-club"));
    assert_eq!(made[0][2]["name"].as_str(), Some("Thursday Swiss"));
    let asked = page.script.calls::<calls::Tournament>();
    assert_eq!(
        asked.last().expect("the new event")[0].as_str(),
        Some("swiss")
    );
}

#[gpui_kit::test]
fn a_refused_join_asks_to_connect_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script
        .answer::<calls::JoinTournament>(Reply::NeedsReconnect);
    page.open_event(TournamentSystem::Arena, ARENA);
    page.click("tournament-join");
    assert!(page.shows("tournaments-reconnect"));
    assert!(page.shows("tournament-join"));
    page.sign_in_again("tournaments-reconnect");
    assert!(!page.shows("tournaments-reconnect"));
    assert_eq!(
        page.script.count::<calls::JoinTournament>(),
        1,
        "joining stays the player's to ask for"
    );
}

#[gpui_kit::test]
fn a_failed_join_can_be_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.script
        .fail::<calls::JoinTournament>("Lichess could not be reached.");
    page.open_event(TournamentSystem::Arena, ARENA);
    page.click("tournament-join");
    let error = page.read(|page| page.acting.error());
    assert!(error.is_some());
    assert!(!page.shows("tournaments-reconnect"));
    assert_ne!(
        page.drawn(|window, _| window.find("tournament-join").disabled()),
        Some(true)
    );
    page.script
        .answer::<calls::JoinTournament>(Reply::Done(true));
    page.click("tournament-join");
    assert_eq!(page.script.count::<calls::JoinTournament>(), 2);
}

#[gpui_kit::test]
fn bulk_pairings_refused_ask_to_connect_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[ACCOUNT, SECOND], false, |script| {
        script.answer::<calls::BulkPairings>(Reply::NeedsReconnect);
    });
    page.click("tournaments-pairings");
    assert!(page.shows("bulk-reconnect"));
    assert!(!page.shows(("bulk-cancel", 0usize)));
}

#[gpui_kit::test]
fn a_team_battles_teams_and_leaders_are_changed(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[ACCOUNT], false, |script| {
        script.fail::<calls::UpdateTeamBattle>("That team does not exist");
    });
    page.open_event(TournamentSystem::Arena, BATTLE);
    page.click("tournaments:teams");
    page.fill_in("Team ids", "kc-club, kc-rivals\nkc-third");
    page.click(("team-battle", 2usize));
    assert!(page.dialog_open(), "refused, so still open");
    page.script
        .answer::<calls::UpdateTeamBattle>(Reply::Done(true));
    let read = page.script.count::<calls::Tournament>();
    page.click(("team-battle", 2usize));
    page.after_animations();
    assert!(!page.dialog_open(), "saved, so closed");
    let sent = page.script.calls::<calls::UpdateTeamBattle>();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1][1].as_str(), Some(BATTLE));
    assert_eq!(sent[1][2], json!(["kc-club", "kc-rivals", "kc-third"]));
    assert_eq!(sent[1][3], json!(5));
    assert!(
        page.script.count::<calls::Tournament>() > read,
        "read again"
    );
}

#[gpui_kit::test]
fn a_swiss_round_is_scheduled_only_in_the_future(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[ACCOUNT], false, |script| {
        script.answer::<calls::ScheduleSwissRound>(Reply::Done(true));
    });
    page.open_event(TournamentSystem::Swiss, SWISS);
    page.click("tournaments:next-round");
    page.fill_in("Next round starts", "2001-01-01 10:00");
    assert!(!page.enabled(("next-round", 2usize)), "long past");
    page.fill_in("Next round starts", "2091-01-01 10:00");
    page.click(("next-round", 2usize));
    page.after_animations();
    assert!(!page.dialog_open(), "scheduled, so closed");
    let sent = page.script.calls::<calls::ScheduleSwissRound>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][1].as_str(), Some(SWISS));
}

#[gpui_kit::test]
fn a_swiss_report_is_saved_where_chosen(cx: &mut gpui_kit::TestAppContext) {
    let folder = tempfile::tempdir().expect("a folder");
    let chosen = folder.path().join("club.trf");
    let mut page = open_with(cx, &[ACCOUNT], false, |script| {
        script.answer::<calls::SwissTrf>("012 Club Swiss".into());
    });
    page.open_event(TournamentSystem::Swiss, SWISS);
    page.click("tournaments:trf");
    let place = chosen.clone();
    page.app
        .cx()
        .simulate_new_path_selection(move |_| Some(place));
    page.settle();
    assert_eq!(
        std::fs::read_to_string(&chosen).expect("the report"),
        "012 Club Swiss"
    );
    assert_eq!(page.notifications(), 1);
    page.script
        .fail::<calls::SwissTrf>("Lichess is down for maintenance");
    page.click("tournaments:trf");
    assert_eq!(page.notifications(), 2, "says why it could not");
    assert!(page.enabled("tournaments:trf"));
}

#[gpui_kit::test]
fn an_events_games_are_downloaded_into_a_database(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[ACCOUNT], false);
    page.open_event(TournamentSystem::Arena, BATTLE);
    assert!(!page.shows("tournaments:download"), "nothing played yet");
    page.open_event(TournamentSystem::Arena, DONE);
    page.click("tournaments:download");
    assert_eq!(page.script.count::<calls::GameDbTournamentInstall>(), 0);
    page.click("target-confirm");
    let sent = page.script.calls::<calls::GameDbTournamentInstall>();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert!(sent[0].contains(&json!(DONE)));
}

#[gpui_kit::test]
fn a_list_left_unanswered_loads_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open_with(cx, &[], false, |script| {
        script.fail_as::<calls::Tournaments>(ErrorKind::Offline);
    });
    assert!(page.shows("tournaments-error"));
    page.when_lichess_answers_again(|script| {
        script.answer::<calls::Tournaments>(list(false));
    });
    assert!(!page.shows("tournaments-error"));
    assert!(page.shows(("arena", 1usize)));
    assert_eq!(page.script.count::<calls::Tournaments>(), 2);
}

#[gpui_kit::test]
fn a_shown_list_is_not_read_again_because_its_refresh_went_unanswered(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut page = open(cx, &[], false);
    page.script
        .fail_as::<calls::Tournaments>(ErrorKind::Offline);
    page.on_page(|page, _, cx| page.refresh(cx));
    assert!(page.read(|page| page.loading.error()).is_some());
    assert!(!page.waits_for_lichess());
}

#[gpui_kit::test]
fn an_event_left_unanswered_loads_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let mut page = open(cx, &[], false);
    page.script.fail_as::<calls::Tournament>(ErrorKind::Offline);
    page.open_event(TournamentSystem::Arena, ARENA);
    assert_eq!(page.script.count::<calls::Tournament>(), 1);
    page.when_lichess_answers_again(|script| script_lichess(script, false));
    assert_eq!(page.script.count::<calls::Tournament>(), 2);
    assert!(page.read(|page| page.open.as_ref().is_some_and(|open| open.detail.is_some())));
}
