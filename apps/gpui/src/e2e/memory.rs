use super::Harness;
use crate::pages::PageExt as _;

fn clock_with_faces_turned(cx: &mut gpui_kit::TestAppContext) -> Harness {
    let mut app = Harness::start(cx);
    app.open("Over the board");
    super::local::wait_resumed(&mut app);
    app.find("chess-board");
    app.click(("local-mode", 1usize));
    app.click(("clock-rotate", 1usize));
    app.click(("clock-rotate", 2usize));
    app
}

fn press_face_in_turn(app: &mut Harness, n: usize) {
    app.click(("clock-face", 1 + n % 2));
}

fn resident_mib() -> Option<f64> {
    let statm = std::fs::read_to_string("/proc/self/statm").ok()?;
    let pages: f64 = statm.split_whitespace().nth(1)?.parse().ok()?;
    Some(pages * 4096. / (1024. * 1024.))
}

#[gpui_kit::test]
#[ignore = "a benchmark: prints memory growth; run with --ignored --nocapture"]
fn turned_clock_faces_counting_down(cx: &mut gpui_kit::TestAppContext) {
    let mut app = clock_with_faces_turned(cx);
    for n in 0..20 {
        press_face_in_turn(&mut app, n);
    }
    let Some(base) = resident_mib() else {
        println!("memory turned clock: no /proc on this system");
        return;
    };
    let mut trail = vec![0.];
    let (batches, per_batch) = (4, 50);
    for batch in 0..batches {
        for n in 0..per_batch {
            press_face_in_turn(&mut app, batch * per_batch + n);
        }
        trail.push(resident_mib().unwrap_or(base) - base);
    }
    let presses = (batches * per_batch) as f64;
    let grown = trail.last().copied().unwrap_or_default();
    println!(
        "memory turned clock: {presses} new faces grew the process {grown:.1} MiB \
         ({:.0} KiB per face); after each {per_batch}: {}",
        grown * 1024. / presses,
        trail
            .iter()
            .map(|mib| format!("{mib:.1} MiB"))
            .collect::<Vec<_>>()
            .join(" → ")
    );
}

#[gpui_kit::test]
#[ignore = "needs leak detection: GPUI_LEAK_DETECTION=1 cargo test -p kchess-gpui pages_revisited -- --ignored"]
fn pages_revisited_leave_nothing_more_listening(cx: &mut gpui_kit::TestAppContext) {
    assert!(
        option_env!("GPUI_LEAK_DETECTION").is_some(),
        "build with GPUI_LEAK_DETECTION=1, or nothing is counted"
    );
    let mut app = Harness::start(cx);
    let home = crate::pages::Page::Dashboard.info().label.text();
    let pages: Vec<_> = crate::shell::nav_groups()
        .into_iter()
        .flat_map(|(_, pages)| pages)
        .collect();
    let visit_all = |app: &mut Harness, times: usize| {
        for _ in 0..times {
            for page in &pages {
                app.open(&page.info().label.text());
                app.wait_for_page(*page);
                app.settle();
            }
        }
        app.open(&home);
        app.wait_for_page(crate::pages::Page::Dashboard);
        app.settle();
    };
    visit_all(&mut app, 2);
    let mut alive_after = |rounds: usize| {
        let before = app.with_window(|_, cx| cx.leak_detector_snapshot());
        visit_all(&mut app, rounds);
        app.with_window(|_, cx| new_handles(cx, &before))
    };
    let redrawn = alive_after(1);
    let after_many = alive_after(6);
    assert_eq!(
        after_many, redrawn,
        "six rounds keep no more than the last page drawn does"
    );
}

fn new_handles(cx: &gpui_kit::App, before: &gpui_kit::LeakDetectorSnapshot) -> usize {
    let check = std::panic::AssertUnwindSafe(|| cx.assert_no_new_leaks(before));
    let Err(cause) = std::panic::catch_unwind(check) else {
        return 0;
    };
    let listed = cause.downcast::<String>().expect("the leaks are listed");
    listed.matches("Leaked handle").count()
}
