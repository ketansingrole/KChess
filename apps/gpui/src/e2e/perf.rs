use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, TestAppContext};
use serde_json::json;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Position};

use super::{Harness, draw};
use crate::pages::Page;
use crate::pages::PageExt as _;
use kchess_contracts::calls;
use kchess_domain::library::{MAX_ARCHIVED_GAMES, MAX_STUDIES};

fn xorshift64(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

fn seeded_random_game(seed: &mut u64, plies: usize) -> (Vec<String>, String) {
    let mut pos = Chess::default();
    let (mut moves, mut pgn) = (Vec::new(), String::new());
    for ply in 0..plies {
        let legal = pos.legal_moves();
        if legal.is_empty() {
            break;
        }
        let m = legal[(xorshift64(seed) % legal.len() as u64) as usize];
        if ply % 2 == 0 {
            pgn.push_str(&format!("{}. ", ply / 2 + 1));
        }
        pgn.push_str(&format!("{} ", shakmaty::san::San::from_move(&pos, m)));
        moves.push(UciMove::from_move(m, CastlingMode::Standard).to_string());
        pos.play_unchecked(m);
    }
    pgn.push('*');
    (moves, pgn)
}

fn fill_to_the_library_limits(app: &mut Harness) {
    let mut seed = 0x9E37_79B9_7F4A_7C15;
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    for n in 0..MAX_ARCHIVED_GAMES {
        let (moves, _) = seeded_random_game(&mut seed, 80);
        let game = json!({
            "id": format!("game-{n}"), "source": "computer", "startedAt": n, "updatedAt": n,
            "white": "You", "black": "Stockfish", "result": "*", "reason": "Unfinished",
            "timeControl": "-", "finished": false,
            "setup": { "variant": "standard", "fen": start }, "moves": moves,
        });
        app.request(calls::build(|| {
            Ok(calls::SaveArchivedGame {
                game: kchess_contracts::check::ArchivedGame::new(game)?,
            })
        }));
    }
    for n in 0..MAX_STUDIES {
        let (_, pgn) = seeded_random_game(&mut seed, 60);
        let command = json!({ "op": "save", "name": format!("Study {n}"), "pgn": pgn });
        app.request(calls::StudyCommand {
            command: serde_json::from_value(command).expect("a study command"),
            incremental: None,
            based_on: None,
        });
    }
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

fn resident_mib() -> f64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            let line = status.lines().find(|line| line.starts_with("VmRSS:"))?;
            line.split_whitespace().nth(1)?.parse::<f64>().ok()
        })
        .map_or(0., |kib| kib / 1024.)
}

fn timed_start(
    cx: TestAppContext,
    profile: tempfile::TempDir,
    lichess: std::sync::Arc<kchess_standin::lichess::Lichess>,
) -> (Harness, [f64; 3]) {
    let mut cx = cx;
    crate::profile::TEST_DATA_DIR.set(Some(profile.path().to_path_buf()));
    cx.executor().allow_parking();
    let dir = profile.path().to_path_buf();
    cx.update(|cx| {
        super::use_layout(cx, lichess);
        crate::startup::init(cx);
        cx.set_reduce_motion(true);
    });
    let started = Instant::now();
    loop {
        match cx.update(|cx| crate::core::start(dir.clone(), cx)) {
            Ok(()) => break,
            Err(cause)
                if cause.contains("already running") && started.elapsed() < super::TIMEOUT =>
            {
                std::thread::sleep(Duration::from_millis(20))
            }
            Err(cause) => panic!("the core opens the profile: {cause:?}"),
        }
    }
    let core = started.elapsed();
    let started = Instant::now();
    cx.update(crate::startup::start);
    super::started(&mut cx);
    let models = started.elapsed();
    let window = cx
        .update(|cx| cx.windows().first().copied())
        .expect("the main window opened");
    let started = Instant::now();
    cx.update_window(window, |_, window, cx| draw(window, cx))
        .expect("the window draws");
    let frame = started.elapsed();
    cx.run_until_parked();
    let mut app = Harness {
        cx,
        window,
        profile: Some(profile),
        owns_app: true,
        quit: false,
    };
    app.find("settings");
    (app, [ms(core), ms(models), ms(frame)])
}

fn open_once_settled(app: &mut Harness, page: Page) -> f64 {
    app.settle();
    opening(app, page)
}

#[inline(never)]
fn opening(app: &mut Harness, page: Page) -> f64 {
    let started = Instant::now();
    app.cx
        .update_window(app.window, |_, window, cx| {
            crate::shell::open(page, window, cx);
            draw(window, cx);
        })
        .expect("the window is open");
    ms(started.elapsed())
}

fn six_wheel_steps(app: &mut Harness) -> Vec<f64> {
    app.settle();
    (0..6).map(|_| scrolling(app)).collect()
}

#[inline(never)]
fn scrolling(app: &mut Harness) -> f64 {
    use gpui_kit::InputEvent as _;
    let started = Instant::now();
    app.cx
        .update_window(app.window, |_, window, cx| {
            let size = window.viewport_size();
            let past_the_sidebar = gpui_kit::point(size.width * 0.6, size.height * 0.5);
            let wheel = gpui_kit::ScrollEvent {
                position: past_the_sidebar,
                delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(
                    gpui_kit::px(0.),
                    gpui_kit::px(-300.),
                )),
                ..Default::default()
            };
            window.dispatch_event(wheel.to_platform_input(), cx);
            draw(window, cx);
        })
        .expect("the window is open");
    ms(started.elapsed())
}

#[gpui_kit::test]
#[ignore = "a benchmark: run with --ignored --nocapture"]
fn start_and_open_every_page_over_a_full_profile(cx: &mut TestAppContext) {
    let mut app = Harness::start(cx);
    fill_to_the_library_limits(&mut app);
    let mut starts: Vec<[f64; 3]> = Vec::new();
    let mut pages: Vec<(Page, gpui_kit::SharedString)> = Page::all()
        .map(|page| (page, page.info().label.text()))
        .collect();
    if let Some(only) = kchess_host::env::var("KCHESS_PERF_PAGES") {
        pages.retain(|(_, label)| only.split(',').any(|name| *name == **label));
    }
    let mut first: Vec<Vec<f64>> = vec![Vec::new(); pages.len()];
    let mut again: Vec<Vec<f64>> = vec![Vec::new(); pages.len()];
    let mut scrolls: Vec<Vec<f64>> = vec![Vec::new(); pages.len()];
    let mut grown: Vec<f64> = Vec::new();
    for _ in 0..5 {
        let profile = app.profile.take().expect("the profile");
        let lichess = app.lichess();
        let next = app.cx.new_app();
        drop(app);
        let (started, times) = timed_start(next, profile, lichess);
        app = started;
        starts.push(times);
        {
            app.settle();
            let before = resident_mib();
            let all =
                kchess_host::env::var("KCHESS_PERF_PREWARM").is_some_and(|mode| mode == "all");
            app.cx
                .update_window(app.window, |_, window, cx| {
                    crate::shell::prewarm(window, cx);
                    if all {
                        for (page, _) in &pages {
                            crate::shell::prepare(*page, window, cx);
                        }
                    }
                    draw(window, cx);
                })
                .expect("the window is open");
            app.settle();
            grown.push(resident_mib() - before);
        }
        for (n, (page, _)) in pages.iter().enumerate() {
            first[n].push(open_once_settled(&mut app, *page));
        }
        for (n, (page, _)) in pages.iter().enumerate() {
            again[n].push(open_once_settled(&mut app, *page));
            scrolls[n].extend(six_wheel_steps(&mut app));
        }
    }
    if !grown.is_empty() {
        println!(
            "made ahead: resident memory +{:.1} MiB",
            median(grown.clone())
        );
    }
    let phase = |n: usize| median(starts.iter().map(|times| times[n]).collect());
    println!(
        "start: core {:.1} ms, models and window {:.1} ms, first frame {:.1} ms",
        phase(0),
        phase(1),
        phase(2)
    );
    for (n, (_, label)) in pages.iter().enumerate() {
        println!(
            "open {label}: first {:.1} ms, again {:.1} ms, scroll step {:.1} ms",
            median(first[n].clone()),
            median(again[n].clone()),
            median(scrolls[n].clone())
        );
    }
}

#[gpui_kit::test]
#[ignore = "a benchmark: run with --ignored --nocapture"]
fn redraws_of_a_reviewed_game_and_a_studies_search(cx: &mut TestAppContext) {
    use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
    let mut app = Harness::start(cx);
    let mut seed = 0x2545_F491_4F6C_DD1D;
    let (_, pgn) = seeded_random_game(&mut seed, 80);
    app.open("Analysis board");
    super::analysis::import(&mut app, &pgn);
    app.click(("analysis-tools", 1usize));
    app.click("review-start");
    app.wait_for("the review to finish", |window, _| {
        window.try_find("practice-review-mistakes").is_some()
            && window.try_find("review-stop").is_none()
            && window.try_find("review-start").is_none()
    });
    app.click(("analysis-tools", 0usize));
    app.settle();
    let mut redraws = Vec::new();
    for _ in 0..500 {
        redraws.push(redrawing(&mut app));
    }
    for n in 0..MAX_STUDIES {
        let (_, pgn) = seeded_random_game(&mut seed, 60);
        let command = json!({ "op": "save", "name": format!("Study {n}"), "pgn": pgn });
        app.request(calls::StudyCommand {
            command: serde_json::from_value(command).expect("a study command"),
            incremental: None,
            based_on: None,
        });
    }
    app.changed_elsewhere(&[kchess_contracts::types::ProfileArea::Studies]);
    app.open("Studies");
    app.wait_for("the studies", |window, _| {
        window.try_find_by_label("Actions for Study 49").is_some()
    });
    app.click_label("Search studies");
    app.settle();
    let mut keys = Vec::new();
    for _ in 0..20 {
        for key in ["s", "t", "u", "d", "y", " ", "4", "2"] {
            keys.push(keystroke(&mut app, |window, cx| window.input(key, cx)));
        }
        for _ in 0..8 {
            keys.push(keystroke(&mut app, |window, cx| {
                window.press("backspace", cx)
            }));
        }
    }
    app.type_text("study 42");
    app.wait_for("the search to find one study", |window, _| {
        window.try_find_by_label("Actions for Study 42").is_some()
            && window.try_find_by_label("Actions for Study 7").is_none()
    });
    println!(
        "reviewed game (80 plies), page redraw: median {:.3} ms, p90 {:.3} ms",
        median(redraws.clone()),
        percentile(redraws, 0.9)
    );
    println!(
        "Studies search over 50 studies (the most a library holds), keystroke and frame: median {:.3} ms, p90 {:.3} ms",
        median(keys.clone()),
        percentile(keys, 0.9)
    );
}

fn percentile(mut values: Vec<f64>, p: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() - 1) as f64 * p).round() as usize]
}

#[inline(never)]
fn redrawing(app: &mut Harness) -> f64 {
    use crate::pages::analysis::AnalysisPage;
    app.cx.run_until_parked();
    let started = Instant::now();
    app.cx
        .update_window(app.window, |_, window, cx| {
            if let Some(page) = crate::shell::view::<AnalysisPage>(cx) {
                page.update(cx, |_, cx| cx.notify());
            }
            draw(window, cx);
        })
        .expect("the window is open");
    ms(started.elapsed())
}

#[inline(never)]
fn keystroke(
    app: &mut Harness,
    key: impl FnOnce(&mut gpui_kit::Window, &mut gpui_kit::App),
) -> f64 {
    app.cx.run_until_parked();
    let started = Instant::now();
    app.cx
        .update_window(app.window, |_, window, cx| {
            key(window, cx);
            draw(window, cx);
        })
        .expect("the window is open");
    ms(started.elapsed())
}

const LINE: [&str; 12] = [
    "e2e4", "e7e5", "g1f3", "b8c6", "f1b5", "a7a6", "b5a4", "g8f6", "e1g1", "f8e7", "f1e1", "b7b5",
];

fn launched_window_ms(mut cx: TestAppContext) -> f64 {
    let profile = tempfile::tempdir().expect("a temporary profile");
    crate::profile::TEST_DATA_DIR.set(Some(profile.path().to_path_buf()));
    cx.update(|cx| {
        crate::startup::init(cx);
    });
    let began = Instant::now();
    let never = cx.update(|cx| {
        cx.background_spawn(futures::future::pending::<
            Result<crate::core::Opened, String>,
        >())
    });
    cx.update(|cx| crate::launch::begin_with(crate::launch::Look::default(), never, cx, |_| {}));
    cx.run_until_parked();
    let window = cx
        .update(|cx| cx.windows().first().copied())
        .expect("the launch window");
    cx.update_window(window, |_, window, cx| draw(window, cx))
        .expect("the window draws");
    let shown = ms(began.elapsed());
    crate::profile::TEST_DATA_DIR.set(None);
    shown
}

struct Launch {
    ready_ms: f64,
    main_thread_ms: f64,
}

type Open = fn(&kchess_client::Layout, std::path::PathBuf) -> Result<crate::core::Opened, String>;

fn launched(cx: &mut TestAppContext, open: Open) -> (Harness, Launch) {
    let profile = tempfile::tempdir().expect("a temporary profile");
    crate::profile::TEST_DATA_DIR.set(Some(profile.path().to_path_buf()));
    cx.executor().allow_parking();
    cx.update(|cx| {
        super::use_layout(cx, super::stand_in());
        crate::startup::init(cx);
        cx.set_reduce_motion(true);
        cx.set_global(kchess_ui_data::room::PinnedFreeSpace(super::ROOMY));
    });
    let began = Instant::now();
    let (layout, dir) = (
        cx.update(|cx| crate::core::layout(cx)),
        profile.path().to_path_buf(),
    );
    let (opened_in, opening_took) = std::sync::mpsc::channel();
    let opening = cx.update(|cx| {
        cx.background_spawn(async move {
            let began = Instant::now();
            let opened = open(&layout, dir);
            let _ = opened_in.send(began.elapsed());
            opened
        })
    });
    cx.update(|cx| {
        crate::launch::begin_with(
            crate::launch::Look::default(),
            opening,
            cx,
            crate::startup::start,
        )
    });
    let waited = super::waiting_for_other_threads_until_started(cx);
    let window = cx
        .update(|cx| cx.windows().first().copied())
        .expect("the window");
    cx.update_window(window, |_, window, cx| draw(window, cx))
        .expect("the window draws");
    let ready = began.elapsed();
    let off_the_main_thread = waited + opening_took.try_recv().expect("the core was opened");
    let app = Harness {
        cx: cx.clone(),
        window,
        profile: Some(profile),
        owns_app: false,
        quit: false,
    };
    let launch = Launch {
        ready_ms: ms(ready),
        main_thread_ms: ms(ready.saturating_sub(off_the_main_thread)),
    };
    (app, launch)
}

#[gpui_kit::test]
fn a_core_slow_to_open_is_not_the_main_threads_time(cx: &mut TestAppContext) {
    const STALL: Duration = Duration::from_millis(400);
    let (_app, launch) = launched(cx, |layout, dir| {
        std::thread::sleep(STALL);
        crate::core::open_profile(layout, dir)
    });
    assert!(launch.ready_ms >= ms(STALL), "{} ms", launch.ready_ms);
    assert!(
        launch.main_thread_ms <= launch.ready_ms - ms(STALL),
        "{} ms of {} ms",
        launch.main_thread_ms,
        launch.ready_ms
    );
}

#[inline(never)]
fn moving(app: &mut Harness, uci: &str) -> f64 {
    use crate::pages::local::LocalPage;
    app.cx.run_until_parked();
    let started = Instant::now();
    app.cx
        .update_window(app.window, |_, window, cx| {
            if let Some(local) = crate::shell::view::<LocalPage>(cx) {
                local.update(cx, |local, cx| local.play(uci, cx));
            }
            draw(window, cx);
        })
        .expect("the window is open");
    ms(started.elapsed())
}

#[gpui_kit::test]
#[ignore = "a benchmark: run with --ignored --nocapture"]
fn launch_and_a_move_on_this_platform(cx: &mut TestAppContext) {
    let window = launched_window_ms(cx.new_app());
    let (mut app, launch) = launched(cx, crate::core::open_profile);
    app.cx
        .update_window(app.window, |_, window, cx| {
            crate::shell::open(Page::Local, window, cx)
        })
        .expect("the window is open");
    app.settle();
    let moves: Vec<f64> = LINE.iter().map(|uci| moving(&mut app, uci)).collect();
    app.wait_for_moves(&[
        "e4", "e5", "Nf3", "Nc6", "Bb5", "a6", "Ba4", "Nf6", "O-O", "Be7", "Re1", "b5",
    ]);
    let switches: Vec<f64> = SWITCHES
        .iter()
        .cycle()
        .take(SWITCHES.len() * 2)
        .map(|page| open_once_settled(&mut app, *page))
        .collect();
    let report = json!({
        "platform": std::env::consts::OS,
        "launch_window_ms": window,
        "launch_ready_ms": launch.ready_ms,
        "launch_main_thread_ms": launch.main_thread_ms,
        "input_to_frame_ms_p50": median(moves.clone()),
        "input_to_frame_ms_max": moves.iter().copied().fold(0., f64::max),
        "page_switch_ms_p50": median(switches.clone()),
        "page_switch_ms_max": switches.iter().copied().fold(0., f64::max),
    });
    println!("{report}");
    if let Some(out) = kchess_host::env::var("KCHESS_PERF_OUT") {
        std::fs::write(&out, report.to_string()).expect("the report is written");
    }
    let over = over_ci_budgets(&report);
    assert!(over.is_empty(), "over CI's budgets: {over:?}");
}

const SWITCHES: [Page; 5] = [
    Page::Dashboard,
    Page::Analysis,
    Page::History,
    Page::Openings,
    Page::Local,
];

const CI_BUDGETS: [(&str, f64); 5] = [
    ("launch_window_ms", 100.),
    ("launch_main_thread_ms", 2_000.),
    ("input_to_frame_ms_p50", 50.),
    ("input_to_frame_ms_max", 200.),
    ("page_switch_ms_p50", 150.),
];

fn over_ci_budgets(report: &serde_json::Value) -> Vec<String> {
    CI_BUDGETS
        .iter()
        .filter_map(|(metric, budget)| {
            let figure = report[metric].as_f64()?;
            (figure > *budget).then(|| format!("{metric}: {figure:.0} ms, over {budget:.0} ms"))
        })
        .collect()
}

#[test]
fn a_figure_over_its_ci_budget_is_named() {
    let report = json!({
        "launch_window_ms": 100.,
        "launch_ready_ms": 2_600.,
        "launch_main_thread_ms": 2_500.,
        "input_to_frame_ms_p50": 20.,
        "page_switch_ms_p50": 30.,
    });
    assert_eq!(
        over_ci_budgets(&report),
        ["launch_main_thread_ms: 2500 ms, over 2000 ms"]
    );
}

#[test]
fn a_launch_that_waited_for_the_disk_is_within_ci_budgets() {
    let report = json!({
        "launch_window_ms": 2.7,
        "launch_ready_ms": 3_269.6,
        "launch_main_thread_ms": 46.,
        "input_to_frame_ms_p50": 3.3,
        "input_to_frame_ms_max": 5.,
        "page_switch_ms_p50": 6.7,
    });
    assert_eq!(over_ci_budgets(&report), [""; 0]);
}
