use crate::figures::balance;
use crate::figures::best_and_weakest;
use crate::figures::blunder_rate;
use crate::figures::by_clock;
use crate::figures::by_time;
use crate::figures::seconds;
use crate::{InsightsPage, Link};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, Entity};
use kchess_contracts::calls;
use kchess_contracts::types::Blunders;
use kchess_contracts::types::OpeningRecord;
use kchess_contracts::types::{BlundersByTime, ClockAt, PhaseTime, TimeUseReport};
use kchess_contracts::types::{
    DatabaseSource, EndgameRecord, EndgameReport, GameDbStatus, GameDbStructure, InsightsReport,
    MissedTactic, ProfileArea, StructureRecord, StructureReport, TacticRecord, TacticsReport,
};
use kchess_domain::time_use::Phase;
use kchess_ui_app::fixtures::{database, signed_in};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::testing::OnlyPage;
use std::rc::Rc;

fn open(
    cx: &mut gpui_kit::TestAppContext,
    report: InsightsReport,
) -> (
    Started,
    Script,
    gpui_kit::AnyWindowHandle,
    Entity<InsightsPage>,
    Rc<OnlyPage>,
) {
    let (mut app, script) = Started::scripted(cx);
    script
        .answer::<calls::LoadData>(signed_in(&["alice"]))
        .answer::<calls::GameDbStatus>(GameDbStatus {
            databases: vec![database("own", "Your games", DatabaseSource::Own, 1)],
            busy: false,
        })
        .answer::<calls::Insights>(report);
    app.with_window(|_, cx| {
        kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        script.changed_elsewhere(cx, vec![ProfileArea::GameDb]);
    });
    app.cx().run_until_parked();
    let options = app.with_window(|_, cx| {
        let bounds = gpui_kit::Bounds::centered(
            None,
            gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(3000.)),
            cx,
        );
        gpui_kit::WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
            ..Default::default()
        }
    });
    let (window, page) = app.open_window(options, |window, cx| {
        cx.new(|cx| InsightsPage::new(window, cx))
    });
    let shell = Rc::new(OnlyPage::of(page.clone()));
    app.with_window(|_, cx| cx.set_global(kchess_ui_nav::shell::Navigator(shell.clone())));
    app.cx().run_until_parked();
    (app, script, window, page, shell)
}

fn drawn<R>(
    app: &mut Started,
    window: gpui_kit::AnyWindowHandle,
    read: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App) -> R,
) -> R {
    app.cx().run_until_parked();
    app.cx()
        .update_window(window, |_, window, cx| {
            window.render_frame(cx);
            read(window, cx)
        })
        .expect("the window")
}

fn click(app: &mut Started, window: gpui_kit::AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    drawn(app, window, |window, cx| window.click(id, cx));
    app.cx().run_until_parked();
}

fn report() -> InsightsReport {
    let one = games(1, 0, 0);
    InsightsReport {
        account: "alice".into(),
        total: 1,
        record: one,
        tactics: Some(TacticsReport {
            games: 1,
            kinds: vec![TacticRecord {
                tactic: MissedTactic::MissedFork,
                moves: 1,
                record: one,
            }],
        }),
        endgames: Some(EndgameReport {
            tables: true,
            games: 1,
            won: vec![EndgameRecord {
                material: "KR vs K".into(),
                record: one,
                let_go: vec!["8/8/8/8/8/8/8/KR5k w - - 0 1".into()],
            }],
            drawn: Vec::new(),
        }),
        structures: Some(StructureReport {
            games: 1,
            yours: vec![StructureRecord {
                structure: GameDbStructure::Carlsbad,
                record: one,
            }],
            theirs: Vec::new(),
        }),
        ..Default::default()
    }
}

#[gpui_kit::test]
fn the_breakdowns_open_their_positions_and_games_on_other_pages(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script, window, page, shell) = open(cx, report());
    assert!(app.with_window(|_, cx| page.read(cx).settled()));
    assert_eq!(script.calls::<calls::Insights>().len(), 1);
    let shown = drawn(&mut app, window, |window, _| {
        (
            window.try_find_by_label("Forks missed: once").is_some(),
            window.try_find_by_label("KR vs K: 1 let go").is_some(),
            window.try_find_by_label("Carlsbad").is_some(),
        )
    });
    assert_eq!(shown, (true, true, true));
    click(&mut app, window, ("insights-tactic", 0usize));
    click(&mut app, window, ("insights-endgame-won", 0usize));
    click(&mut app, window, ("insights-structure-yours", 0usize));
    let opened = shell.opened.borrow().clone();
    let query = app.with_window(|_, cx| page.read(cx).query(cx));
    assert_eq!(
        opened,
        [
            format!(
                "Practice:{:?}",
                Link::PractiseTactic {
                    query,
                    tactic: MissedTactic::MissedFork
                }
            ),
            format!(
                "Practice:{:?}",
                Link::YourEndgames(vec!["8/8/8/8/8/8/8/KR5k w - - 0 1".into()])
            ),
            format!(
                "Database:{:?}",
                Link::GamesWithStructure {
                    database: "own".into(),
                    player: "alice".into(),
                    structure: GameDbStructure::Carlsbad,
                }
            ),
        ]
    );
}

#[gpui_kit::test]
fn no_match_leads_to_history(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script, window, _page, shell) = open(cx, InsightsReport::default());
    click(&mut app, window, "insights-history");
    assert_eq!(*shell.opened.borrow(), ["History:LichessGames"]);
}

#[gpui_kit::test]
fn the_first_games_saved_are_reported_and_later_ones_leave_the_report_alone(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut app, script, window, _page, _shell) = open(cx, InsightsReport::default());
    script.answer::<calls::Insights>(report());
    let saved = |app: &mut Started| {
        app.with_window(|_, cx| script.changed_elsewhere(cx, vec![ProfileArea::LichessGames]));
        app.cx().run_until_parked();
    };
    let asked = script.count::<calls::Insights>();
    saved(&mut app);
    assert_eq!(script.count::<calls::Insights>(), asked + 1);
    let shows = |app: &mut Started, id: &'static str| {
        drawn(app, window, |window, _| window.try_find(id).is_some())
    };
    assert!(!shows(&mut app, "insights-history"));
    saved(&mut app);
    assert_eq!(script.count::<calls::Insights>(), asked + 1);
    assert!(!shows(&mut app, "insights-loading"));
}

#[gpui_kit::test]
fn a_failed_report_shows_why_and_asks_again(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script, window, page, _shell) = open(cx, report());
    script.fail::<calls::Insights>("The games could not be read.");
    app.with_window(|_, cx| page.update(cx, |page, cx| page.load(cx)));
    app.cx().run_until_parked();
    assert_eq!(
        app.with_window(|_, cx| page.read(cx).error()),
        Some("The games could not be read.".into())
    );
    script.answer::<calls::Insights>(report());
    click(&mut app, window, "insights-retry");
    assert!(app.with_window(|_, cx| page.read(cx).error().is_none()));
    assert_eq!(script.calls::<calls::Insights>().len(), 3);
}

#[gpui_kit::test]
fn a_report_for_an_account_that_is_gone_does_not_land(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, _script) = Started::scripted(cx);
    let (loading, stale) = app.with_window(|window, cx| {
        let page = cx.new(|cx| InsightsPage::new(window, cx));
        page.update(cx, |page, cx| {
            page.account = "Alice".into();
            page.load(cx);
            let asked = page.loading.current();
            page.account.clear();
            page.load(cx);
            (page.loading.busy(), page.loading.is_current(asked))
        })
    });
    assert!(!loading && !stale);
}

use kchess_contracts::types::GameRecord;

fn games(win: i64, draw: i64, loss: i64) -> GameRecord {
    GameRecord {
        total: win + draw + loss,
        win,
        loss,
        draw,
    }
}

#[test]
fn sections_balance_into_columns_as_css_does() {
    let rows = [2., 6., 5., 4., 7., 6., 9.];
    let heights: Vec<f32> = rows.iter().map(|rows| 70. + rows * 34. + 16.).collect();
    assert_eq!(balance(&heights, 3), vec![0, 3, 5]);
    assert_eq!(balance(&heights, 1), vec![0]);
}

#[test]
fn hours_group_into_four_hour_blocks() {
    let mut hours = vec![GameRecord::default(); 24];
    hours[1] = games(2, 1, 0);
    hours[3] = games(1, 0, 4);
    let blocks = by_time(&hours);
    let hour = kchess_ui::dates::hour_of_day;
    let block = |from, to| format!("{}–{}", hour(from), hour(to));
    assert_eq!(blocks.len(), 6);
    assert_eq!(blocks[0], (block(0, 4), (3., 1., 4.)));
    assert_eq!(blocks[5].0, block(20, 24));
}

#[test]
fn the_best_and_weakest_need_five_games() {
    let opening = |name: &str, win: i64, total: i64| OpeningRecord {
        name: name.into(),
        record: games(win, 0, total - win),
        as_white: 0,
    };
    let openings = [
        opening("Sicilian", 8, 10),
        opening("French", 1, 6),
        opening("Rare", 3, 3),
    ];
    assert_eq!(
        best_and_weakest(&openings),
        Some(("Sicilian".into(), "French".into()))
    );
    assert_eq!(best_and_weakest(&openings[..1]), None);
}

#[test]
fn clock_figures_read_as_words() {
    assert!(by_clock(None).is_empty());
    let time = kchess_contracts::types::TimeUseReport {
        trouble: games(1, 0, 2),
        ..Default::default()
    };
    assert_eq!(
        by_clock(Some(&time)),
        vec![("Short of time".to_string(), (1., 0., 2.))],
        "a side with no games is left out"
    );
    assert_eq!(seconds(4.2), "4.2 s");
    assert_eq!(seconds(65.), "1 min 5 s");
    let rate = |moves, blunders| blunder_rate(&Blunders { moves, blunders });
    assert_eq!(rate(50, 2), Some(4.));
    assert_eq!(rate(0, 0), None);
}

#[gpui_kit::test]
fn a_report_shows_time_use_and_offers_the_tablebases_it_lacks(cx: &mut gpui_kit::TestAppContext) {
    let mut report = report();
    let phase = |phase, seconds, share| PhaseTime {
        phase,
        moves: 10,
        seconds,
        share,
    };
    report.time_use = Some(TimeUseReport {
        games: 4,
        phases: vec![
            phase(Phase::Opening, 3., Some(20.)),
            phase(Phase::Middlegame, 65., None),
            phase(Phase::Endgame, 5., None),
        ],
        clock_at: vec![ClockAt {
            at_move: 20,
            games: 4,
            player: 95.,
            opponent: 120.,
        }],
        blunders: Some(BlundersByTime {
            games: 4,
            short: Blunders {
                moves: 50,
                blunders: 2,
            },
            spare: Blunders {
                moves: 100,
                blunders: 1,
            },
        }),
        ..Default::default()
    });
    report.endgames = Some(EndgameReport {
        tables: false,
        games: 1,
        won: Vec::new(),
        drawn: Vec::new(),
    });
    let (mut app, _script, window, _page, shell) = open(cx, report);
    let shown = |window: &mut gpui_kit::Window, id: &'static str| window.try_find(id).is_some();
    assert!(drawn(&mut app, window, |window, _| shown(
        window,
        "insights-time-use"
    )));
    click(&mut app, window, "insights-endgame-tablebases");
    assert_eq!(*shell.opened.borrow(), ["Settings", "Settings:Storage"]);
}

#[test]
fn a_losing_streak_is_counted_in_the_chosen_language() {
    use crate::draw::streak_now;
    use kchess_ui::text::{Language, use_language_on_this_thread};
    let said = |language, current| {
        use_language_on_this_thread(Some(language));
        streak_now(current)
    };
    let shown = [
        said(Language::English, -1),
        said(Language::English, -2),
        said(Language::German, -1),
        said(Language::German, -2),
        said(Language::Spanish, -2),
    ];
    use_language_on_this_thread(None);
    assert_eq!(
        shown,
        [
            "1 loss in a row now",
            "2 losses in a row now",
            "Jetzt 1 Niederlage in Folge",
            "Jetzt 2 Niederlagen in Folge",
            "2 derrotas seguidas ahora",
        ]
    );
}

#[gpui_kit::test]
fn pawn_structures_are_named_in_the_chosen_language(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    let mut report = report();
    if let Some(structures) = &mut report.structures {
        structures.yours[0].structure = GameDbStructure::IsolatedQueenPawn;
    }
    use_language_on_this_thread(Some(Language::German));
    let (mut app, _script, window, _page, _shell) = open(cx, report);
    let shown = drawn(&mut app, window, |window, _| {
        window.try_find_by_label("Isolierter Damenbauer").is_some()
    });
    use_language_on_this_thread(None);
    assert!(shown);
}

#[gpui_kit::test]
fn a_tactic_missed_once_says_so_in_the_chosen_language(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    use_language_on_this_thread(Some(Language::German));
    let (mut app, _script, window, _page, _shell) = open(cx, report());
    let label = drawn(&mut app, window, |window, _| {
        window
            .try_find(("insights-tactic", 0usize))
            .and_then(|row| row.label().map(str::to_string))
    });
    use_language_on_this_thread(None);
    assert!(
        label
            .as_deref()
            .is_some_and(|label| label.ends_with(": einmal")),
        "{label:?}"
    );
}
