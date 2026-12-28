use gpui_kit::Focusable as _;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::types::{
    LichessTeam, Reply, TeamJoinRequest, TeamList, TeamMember, TeamUpdate, TeamUpdatePage,
    TournamentSummary,
};
use kchess_contracts::{ErrorKind, calls};
use kchess_ui_app::fixtures::{hold_accounts, signed_in};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use serde_json::json;
use std::rc::Rc;

use super::TeamsPage;

const ACCOUNT: &str = "alice";
const CLUB: &str = "kchess-club";
const QUIET: &str = "quiet-bishops";

fn team(id: &str, name: &str, members: u64) -> LichessTeam {
    LichessTeam {
        id: id.into(),
        name: name.into(),
        description: Some("We play on Thursdays.".into()),
        leaders: vec!["leader".into()],
        nb_members: members,
        open: true,
        joined: None,
        requested: None,
    }
}

fn club(leader: bool) -> LichessTeam {
    let mut club = team(CLUB, "KChess Club", 25);
    club.joined = Some(true);
    if leader {
        club.leaders.push(ACCOUNT.into());
    }
    club
}

fn list(teams: Vec<LichessTeam>, page: u32, pages: u32) -> TeamList {
    TeamList {
        total: teams.len() as u64,
        teams,
        page,
        pages,
    }
}

fn messages() -> TeamUpdatePage {
    TeamUpdatePage {
        updates: vec![TeamUpdate {
            id: "u1".into(),
            team: None,
            sender: "leader".into(),
            text: "Club Swiss tonight".into(),
            date: 0,
            seen: false,
        }],
        page: 1,
        pages: 1,
    }
}

fn arena() -> TournamentSummary {
    serde_json::from_value(json!({
        "id": "arena1", "system": "arena", "name": "Club Arena", "status": "created",
        "variant": "standard", "variantName": "Standard", "rated": true,
        "clock": { "limit": 180, "increment": 2 }, "nbPlayers": 12, "startsAt": 0,
        "playable": true,
    }))
    .expect("an arena")
}

fn script_lichess(script: &Script, leader: bool) {
    script
        .on::<calls::SearchTeams>(|call| {
            let text = call.text.map(|text| text.into_string()).unwrap_or_default();
            let page = call.page.map_or(1, |page| page.get());
            Ok(if text == "quiet" || page == 2 {
                list(vec![team(QUIET, "Quiet Bishops", 2)], page as u32, 2)
            } else {
                list(vec![team(CLUB, "KChess Club", 25)], 1, 2)
            })
        })
        .answer::<calls::TeamsOf>(vec![club(leader)])
        .answer::<calls::TeamUpdates>(Reply::Done(messages()))
        .on::<calls::Team>(move |call| {
            Ok(match call.id.as_str() {
                CLUB => club(leader),
                QUIET => LichessTeam {
                    open: false,
                    ..team(QUIET, "Quiet Bishops", 2)
                },
                id => team(id, "Open Rooks", 3),
            })
        })
        .answer::<calls::TeamTournaments>(vec![arena()])
        .answer::<calls::TeamMembers>(vec![
            TeamMember {
                name: "Member01".into(),
                title: None,
                joined_at: Some(0),
            },
            TeamMember {
                name: ACCOUNT.into(),
                title: None,
                joined_at: Some(0),
            },
        ])
        .answer::<calls::TeamRequests>(Reply::Done(vec![TeamJoinRequest {
            name: "hopeful".into(),
            message: Some("I play every Thursday".into()),
            date: 0,
        }]))
        .answer::<calls::JoinTeam>(Reply::Done(true))
        .answer::<calls::LeaveTeam>(Reply::Done(true))
        .answer::<calls::AnswerTeamRequest>(Reply::Done(true))
        .answer::<calls::KickTeamMember>(Reply::Done(true))
        .answer::<calls::MessageTeam>(Reply::Done(true));
}

struct Teams(PageWindow<TeamsPage>);

impl std::ops::Deref for Teams {
    type Target = PageWindow<TeamsPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Teams {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn open(cx: &mut gpui_kit::TestAppContext, account: bool, leader: bool) -> Teams {
    let (mut app, script) = Started::scripted(cx);
    script_lichess(&script, leader);
    app.cx().run_until_parked();
    if account {
        app.with_window(|_, cx| hold_accounts(signed_in(&[ACCOUNT]), cx));
    }
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(3000.));
    let mut teams = Teams(PageWindow::open(app, script, size, TeamsPage::new));
    teams.on_page(|page, _, cx| page.shown(cx));
    teams
}

impl Teams {
    fn open_team(&mut self, id: &str) {
        self.on_page(|page, _, cx| page.show_team(id, cx));
    }
}

#[gpui_kit::test]
fn an_account_connected_on_the_page_loads_its_teams(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, false, false);
    teams.in_window(|_, cx| hold_accounts(signed_in(&[ACCOUNT]), cx));
    assert_eq!(teams.script.count::<calls::TeamsOf>(), 1);
    assert_eq!(teams.script.count::<calls::TeamUpdates>(), 1);
    assert!(teams.shows(("teams-mine", 0usize)));
    assert!(!teams.shows("teams-mine-loading"));
}

#[gpui_kit::test]
fn switching_the_account_reads_the_open_team_again(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.in_window(|_, cx| hold_accounts(signed_in(&[ACCOUNT, "bob"]), cx));
    teams.open_team(CLUB);
    assert!(teams.shows("teams-leave"));
    teams
        .script
        .answer::<calls::Team>(team(CLUB, "KChess Club", 25));
    let held = teams.script.hold::<calls::Team>();
    teams.in_window(|_, cx| kchess_ui_app::accounts::set_active_account("bob", cx));
    assert!(
        !teams.shows("teams-leave"),
        "bob is not shown what alice may do"
    );
    held.release_one(0);
    teams.settle();
    let asked = teams.script.calls::<calls::Team>();
    assert_eq!(asked.last().expect("the team")[1].as_str(), Some("bob"));
    assert!(teams.shows("teams-join"));
}

#[gpui_kit::test]
fn join_enters_an_open_team(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.open_team("open-rooks");
    teams.script.answer::<calls::Team>(LichessTeam {
        joined: Some(true),
        ..team("open-rooks", "Open Rooks", 4)
    });
    teams.click("teams-join");
    let joins = teams.script.calls::<calls::JoinTeam>();
    assert_eq!(joins.len(), 1);
    assert_eq!(joins[0][0].as_str(), Some(ACCOUNT));
    assert_eq!(joins[0][1].as_str(), Some("open-rooks"));
    assert!(joins[0][2].is_null(), "no message for an open team");
    assert!(teams.shows("teams-leave"));
}

#[gpui_kit::test]
fn joining_while_the_team_still_loads_ends_on_the_team_as_a_member(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut teams = open(cx, true, false);
    let events = teams.script.hold::<calls::TeamTournaments>();
    let members = teams.script.hold::<calls::TeamMembers>();
    teams.open_team("open-rooks");
    assert_eq!((events.held(), members.held()), (1, 1));
    let join = teams.script.hold::<calls::JoinTeam>();
    teams.click("teams-join");
    let again = teams.script.hold::<calls::Team>();
    teams.script.answer::<calls::Team>(LichessTeam {
        joined: Some(true),
        ..team("open-rooks", "Open Rooks", 4)
    });
    join.release();
    teams.settle();
    assert!(teams.shows("teams-leave"), "the answer alone turns it");
    events.release();
    members.release();
    teams.settle();
    assert!(teams.shows("teams-leave"), "the overtaken reads keep it");
    assert_eq!(again.held(), 1, "the team is read again after the join");
    again.release();
    teams.settle();
    assert!(teams.shows("teams-leave"));
    assert!(!teams.shows("teams-join"));
    assert_eq!(teams.script.count::<calls::JoinTeam>(), 1);
    let members = teams.read(|page| page.view.team.as_ref().map(|team| team.nb_members));
    assert_eq!(members, Some(4));
}

#[gpui_kit::test]
fn leave_asks_then_leaves(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.open_team(CLUB);
    teams.click("teams-leave");
    assert_eq!(teams.script.count::<calls::LeaveTeam>(), 0, "asked first");
    teams.click("ok");
    let leaves = teams.script.calls::<calls::LeaveTeam>();
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0][1].as_str(), Some(CLUB));
}

#[gpui_kit::test]
fn a_leader_removes_a_member_once_confirmed(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, true);
    teams.open_team(CLUB);
    assert!(
        !teams.shows(("teams-kick", 1usize)),
        "the leader themselves"
    );
    teams.click(("teams-kick", 0usize));
    assert_eq!(
        teams.script.count::<calls::KickTeamMember>(),
        0,
        "asked first"
    );
    teams.click("ok");
    let kicks = teams.script.calls::<calls::KickTeamMember>();
    assert_eq!(kicks.len(), 1);
    assert_eq!(kicks[0][2].as_str(), Some("Member01"));
    let members = teams.read(|page| page.view.team.as_ref().map(|team| team.nb_members));
    assert_eq!(members, Some(24));
}

#[gpui_kit::test]
fn a_team_of_thousands_draws_one_page_of_members(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.script.answer::<calls::TeamMembers>(
        (0..5_000)
            .map(|n| TeamMember {
                name: format!("member{n:04}"),
                title: None,
                joined_at: Some(0),
            })
            .collect::<Vec<_>>(),
    );
    teams.open_team(CLUB);
    let drawn = |teams: &mut Teams| {
        teams.drawn(|window, _| {
            (0..100usize)
                .filter(|row| window.try_find(("teams-member", *row)).is_some())
                .count()
        })
    };
    assert_eq!(drawn(&mut teams), super::team::MEMBERS_PAGE);
    teams.on_page(|page, _, cx| {
        page.view.members_page = 249;
        cx.notify();
    });
    assert_eq!(drawn(&mut teams), super::team::MEMBERS_PAGE);
    assert_eq!(
        teams.label(("teams-member-name", 0usize)).as_deref(),
        Some("@member4980")
    );
}

#[gpui_kit::test]
fn forward_returns_to_the_team_left_with_back(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_nav::page::PageView as _;
    let mut teams = open(cx, true, false);
    teams.open_team(CLUB);
    teams.on_page(|page, window, cx| {
        page.step(-1, window, cx);
        assert!(page.view.id.is_none());
        assert!(page.can_step(1, cx));
        page.step(1, window, cx);
        assert_eq!(page.view.id.as_deref(), Some(CLUB));
        assert!(!page.can_step(1, cx));
    });
}

#[gpui_kit::test]
fn the_most_popular_teams_are_listed_a_page_at_a_time(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, false, false);
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("KChess Club, 25 members")
    );
    teams.click("teams-found-page-2");
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("Quiet Bishops, 2 members")
    );
    let pages: Vec<_> = teams
        .script
        .calls::<calls::SearchTeams>()
        .iter()
        .map(|args| args[1].as_u64())
        .collect();
    assert_eq!(pages, [Some(1), Some(2)]);
    assert_eq!(teams.script.count::<calls::TeamsOf>(), 0);
    assert!(!teams.shows("teams-updates-reconnect"));
}

#[gpui_kit::test]
fn a_search_finds_teams_by_name(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, false, false);
    let search = teams.read(|page| page.search.clone());
    teams.drawn(|window, cx| {
        search.update(cx, |search, cx| search.set_value("quiet", window, cx));
        search.read(cx).focus_handle(cx).focus(window, cx);
    });
    teams.drawn(|window, cx| window.press("enter", cx));
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("Quiet Bishops, 2 members")
    );
    assert!(!teams.shows(("teams-found", 1usize)));
    assert_eq!(
        teams
            .script
            .calls::<calls::SearchTeams>()
            .last()
            .expect("a search")[0]
            .as_str(),
        Some("quiet")
    );
    teams.drawn(|window, cx| window.press("secondary-a", cx));
    teams.drawn(|window, cx| window.press("backspace", cx));
    assert_eq!(
        teams.label(("teams-found", 0usize)).as_deref(),
        Some("KChess Club, 25 members")
    );
}

#[gpui_kit::test]
fn a_team_shows_its_members_and_events(cx: &mut gpui_kit::TestAppContext) {
    let opened: Rc<std::cell::RefCell<Vec<String>>> = Rc::default();
    let mut teams = open(cx, false, false);
    let seen = opened.clone();
    teams.app.with_window(move |_, cx| {
        cx.set_global(kchess_ui_data::player_search::OpenPlayer(|name, _, cx| {
            cx.global::<Players>().0.borrow_mut().push(name.to_string());
        }));
        cx.set_global(Players(seen));
    });
    teams.click(("teams-found", 0usize));
    assert!(teams.shows(("teams-member", 0usize)));
    assert!(
        teams
            .label(("teams-event", 0usize))
            .is_some_and(|label| label.starts_with("Club Arena, 3+2 rated, 12 players"))
    );
    assert!(!teams.shows("teams-join"));
    teams.click(("teams-event", 0usize));
    teams.click(("teams-member-name", 0usize));
    assert_eq!(
        *teams.shell.opened.borrow(),
        [format!(
            "Tournaments:{:?}",
            Link::Tournament {
                system: kchess_contracts::types::TournamentSystem::Arena,
                id: "arena1".into()
            }
        )]
    );
    assert_eq!(*opened.borrow(), ["Member01"]);
    teams.step_back();
    assert!(teams.shows(("teams-found", 0usize)));
}

struct Players(Rc<std::cell::RefCell<Vec<String>>>);

impl gpui_kit::Global for Players {}

#[gpui_kit::test]
fn joining_a_reviewed_team_sends_a_message(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.open_team(QUIET);
    teams.click("teams-join");
    assert_eq!(teams.script.count::<calls::JoinTeam>(), 0, "asked first");
    teams.script.answer::<calls::Team>(LichessTeam {
        open: false,
        requested: Some(true),
        ..team(QUIET, "Quiet Bishops", 2)
    });
    teams.click_label("Message to the leaders");
    teams.type_text("I play in the club every Thursday night");
    teams.click("team-join-send");
    let joins = teams.script.calls::<calls::JoinTeam>();
    assert_eq!(joins.len(), 1);
    assert_eq!(
        joins[0][2].as_str(),
        Some("I play in the club every Thursday night")
    );
    assert!(teams.shows("teams-requested"));
}

#[gpui_kit::test]
fn a_leader_answers_requests_to_join(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, true);
    teams.open_team(CLUB);
    assert!(teams.drawn(|window, _| window.try_find_by_label("@hopeful").is_some()));
    teams.click(("teams-accept", 0usize));
    let answers = teams.script.calls::<calls::AnswerTeamRequest>();
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0][2].as_str(), Some("hopeful"));
    assert_eq!(answers[0][3].as_bool(), Some(true));
    assert!(!teams.shows(("teams-accept", 0usize)));
    teams.open_team(CLUB);
    teams.click(("teams-decline", 0usize));
    let answers = teams.script.calls::<calls::AnswerTeamRequest>();
    assert_eq!(answers[1][3].as_bool(), Some(false));
}

#[gpui_kit::test]
fn a_leader_messages_every_member(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, true);
    teams.open_team(CLUB);
    teams.click("teams-message");
    teams.type_text("Club Swiss tonight");
    teams.click("team-message-send");
    assert_eq!(teams.script.count::<calls::MessageTeam>(), 0, "asked first");
    teams.click("ok");
    let sent = teams.script.calls::<calls::MessageTeam>();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][2].as_str(), Some("Club Swiss tonight"));
}

#[gpui_kit::test]
fn the_accounts_teams_and_their_messages_are_listed(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    assert_eq!(
        teams.label(("teams-mine", 0usize)).as_deref(),
        Some("KChess Club, 25 members")
    );
    assert!(
        teams.label(("teams-update", 0usize)).is_some_and(
            |label| label.starts_with("@leader") && label.ends_with("Club Swiss tonight")
        )
    );
    assert_eq!(
        teams.script.calls::<calls::TeamsOf>()[0][0].as_str(),
        Some(ACCOUNT)
    );
}

#[gpui_kit::test]
fn a_team_that_fails_to_load_can_be_asked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams
        .script
        .fail::<calls::Team>("Lichess could not be reached.");
    teams.open_team(CLUB);
    assert!(teams.drawn(|window, _| { window.try_find_by_label("Try again").is_some() }));
    assert!(teams.shows("teams-team-retry"));
    teams.script.answer::<calls::Team>(club(false));
    teams.click("teams-team-retry");
    assert_eq!(teams.script.count::<calls::Team>(), 2);
    assert!(teams.shows("teams-leave"));
}

#[gpui_kit::test]
fn a_team_is_read_before_its_tournaments_and_members(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    let held = teams.script.hold::<calls::Team>();
    teams.open_team(CLUB);
    assert_eq!(teams.script.count::<calls::Team>(), 1);
    assert_eq!(teams.script.count::<calls::TeamTournaments>(), 0);
    assert_eq!(teams.script.count::<calls::TeamMembers>(), 0);
    held.release_one(0);
    teams.settle();
    assert_eq!(teams.script.count::<calls::TeamTournaments>(), 1);
    assert_eq!(teams.script.count::<calls::TeamMembers>(), 1);
    assert!(teams.shows(("teams-event", 0usize)));
    assert!(teams.shows(("teams-member", 0usize)));
}

#[gpui_kit::test]
fn a_refresh_whose_team_fails_still_reads_its_tournaments_and_members(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut teams = open(cx, true, false);
    teams.open_team(CLUB);
    teams
        .script
        .fail::<calls::Team>("Lichess could not be reached.");
    teams.open_team(CLUB);
    assert_eq!(teams.script.count::<calls::Team>(), 2);
    assert_eq!(teams.script.count::<calls::TeamTournaments>(), 2);
    assert_eq!(teams.script.count::<calls::TeamMembers>(), 2);
    assert!(teams.shows("teams-leave"));
}

#[gpui_kit::test]
fn tournaments_that_fail_are_asked_again_without_the_team(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams
        .script
        .fail::<calls::TeamTournaments>("Lichess could not be reached.");
    teams.open_team(CLUB);
    teams.script.answer::<calls::TeamTournaments>(vec![arena()]);
    teams.click("teams-events-retry");
    assert_eq!(teams.script.count::<calls::TeamTournaments>(), 2);
    assert_eq!(teams.script.count::<calls::Team>(), 1);
    assert!(teams.shows(("teams-event", 0usize)));
}

#[gpui_kit::test]
fn a_refused_write_asks_to_connect_again(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams
        .script
        .answer::<calls::LeaveTeam>(Reply::NeedsReconnect);
    teams.open_team(CLUB);
    teams.click("teams-leave");
    teams.click("ok");
    assert!(teams.shows("teams-reconnect"));
    assert!(teams.shows("teams-leave"));
    teams.sign_in_again("teams-reconnect");
    assert!(!teams.shows("teams-reconnect"));
    assert_eq!(teams.script.count::<calls::LeaveTeam>(), 1);
    teams.click("teams-leave");
    teams.click("ok");
    assert!(teams.shows("teams-reconnect"));
    teams.open_team("open-rooks");
    assert!(!teams.shows("teams-reconnect"));
}

#[gpui_kit::test]
fn messages_that_need_a_new_login_ask_for_one(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    assert!(!teams.shows("teams-updates-reconnect"));
    teams
        .script
        .answer::<calls::TeamUpdates>(Reply::NeedsReconnect);
    teams.update(|page, _, cx| page.load_account(cx));
    assert!(teams.shows("teams-updates-reconnect"));
    assert!(!teams.shows(("teams-update", 0usize)));
    let asked = teams.script.count::<calls::TeamUpdates>();
    teams.sign_in_again("teams-updates-reconnect");
    assert!(teams.shows("teams-updates-reconnect"), "still refused");
    assert_eq!(teams.script.count::<calls::TeamUpdates>(), asked + 1);
    teams
        .script
        .answer::<calls::TeamUpdates>(Reply::Done(TeamUpdatePage::default()));
    teams.sign_in_again("teams-updates-reconnect");
    assert!(!teams.shows("teams-updates-reconnect"));
    assert_eq!(teams.script.count::<calls::TeamUpdates>(), asked + 2);
}

#[gpui_kit::test]
fn the_lists_left_unanswered_load_once_lichess_answers_again(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script_lichess(&script, false);
    script
        .fail_as::<calls::SearchTeams>(ErrorKind::Offline)
        .fail_as::<calls::TeamsOf>(ErrorKind::Offline)
        .fail_as::<calls::TeamUpdates>(ErrorKind::TimedOut);
    app.with_window(|_, cx| hold_accounts(signed_in(&[ACCOUNT]), cx));
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(3000.));
    let mut teams = Teams(PageWindow::open(app, script, size, TeamsPage::new));
    teams.on_page(|page, _, cx| page.shown(cx));
    assert!(teams.shows("teams-found-retry") && teams.shows("teams-mine-retry"));
    teams.when_lichess_answers_again(|script| script_lichess(script, false));
    assert!(teams.shows(("teams-found", 0usize)) && teams.shows(("teams-mine", 0usize)));
    assert!(teams.shows(("teams-update", 0usize)));
    assert_eq!(teams.script.count::<calls::SearchTeams>(), 2);
    assert_eq!(teams.script.count::<calls::TeamsOf>(), 2);
    assert_eq!(teams.script.count::<calls::TeamUpdates>(), 2);
    assert!(!teams.waits_for_lichess(), "the page shows its lists");
}

#[gpui_kit::test]
fn an_open_team_left_unanswered_loads_once_lichess_answers_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut teams = open(cx, true, false);
    teams
        .script
        .fail_as::<calls::Team>(ErrorKind::Offline)
        .fail_as::<calls::TeamTournaments>(ErrorKind::Offline)
        .fail_as::<calls::TeamMembers>(ErrorKind::Offline);
    teams.open_team(CLUB);
    assert!(teams.shows("teams-team-retry"));
    teams.when_lichess_answers_again(|script| script_lichess(script, false));
    assert!(teams.shows("teams-leave") && !teams.shows("teams-team-retry"));
    assert_eq!(teams.script.count::<calls::Team>(), 2);
    assert_eq!(teams.script.count::<calls::TeamMembers>(), 2);
    assert_eq!(teams.script.count::<calls::TeamTournaments>(), 2);
}

#[gpui_kit::test]
fn a_list_lichess_answered_with_a_failure_is_left_to_the_player(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, false, false);
    for kind in [
        ErrorKind::RateLimited,
        ErrorKind::Login,
        ErrorKind::NotFound,
        ErrorKind::Refused,
        ErrorKind::Unavailable,
    ] {
        teams.script.fail_as::<calls::SearchTeams>(kind);
        teams.on_page(|page, _, cx| page.find(0, cx));
        assert!(teams.shows("teams-found-retry"), "{kind:?}");
        assert!(!teams.waits_for_lichess(), "{kind:?}");
    }
}

#[gpui_kit::test]
fn a_search_being_typed_is_left_alone_when_lichess_answers_again(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut teams = open(cx, false, false);
    teams
        .script
        .fail_as::<calls::SearchTeams>(ErrorKind::Offline);
    teams.on_page(|page, _, cx| page.find(0, cx));
    assert!(teams.waits_for_lichess());
    let search = teams.read(|page| page.search.clone());
    teams.drawn(|window, cx| {
        search.update(cx, |search, cx| search.set_value("qui", window, cx));
    });
    assert!(!teams.waits_for_lichess());
}

#[gpui_kit::test]
fn the_page_of_messages_shown_is_kept_when_the_teams_load_again(cx: &mut gpui_kit::TestAppContext) {
    let mut teams = open(cx, true, false);
    teams.script.fail_as::<calls::TeamsOf>(ErrorKind::Offline);
    teams.on_page(|page, _, cx| {
        page.load_account(cx);
        page.load_updates(1, cx);
    });
    let asked = teams.script.count::<calls::TeamUpdates>();
    teams.when_lichess_answers_again(|script| script_lichess(script, false));
    assert!(teams.shows(("teams-mine", 0usize)));
    assert_eq!(teams.read(|page| page.updates_page), 1);
    assert_eq!(teams.script.count::<calls::TeamUpdates>(), asked);
}
