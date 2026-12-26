use crate::prefs::ViewPreference;
use kchess_domain::variant::Setup;
use kchess_ui::text::Message;
use std::collections::BTreeMap;
use std::time::Duration;

use gpui_kit::profiler::journal::{ForegroundEvent, ForegroundJournalEntry};
use gpui_kit::profiler::{ViewPhase, set_trace_enabled};
use gpui_kit::*;
use serde_json::{Value, json};

use crate::game::session::SessionSaver;
use crate::pages::Page;
use crate::pages::PageExt as _;
use crate::pages::analysis::AnalysisPage;
use crate::pages::local::LocalPage;
use crate::shell;

const WARM_UP: Duration = Duration::from_secs(5);
const DRAIN_EVERY: Duration = Duration::from_millis(250);
const RUY_LOPEZ: [&str; 24] = kchess_domain::training::openings::RUY_LOPEZ_CHIGORIN;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scenario {
    HomeIdle,
    LocalClock,
    BoardAnimation,
    AnalysisEngine,
    AnalysisStepping,
    OpeningsShell,
    LichessIdle,
    LichessGame,
    LichessTv,
    PagesTour,
    LocalMove,
    WindowResize,
}

impl Scenario {
    fn of(name: &str) -> Option<Scenario> {
        Some(match name {
            "home-idle" => Scenario::HomeIdle,
            "local-clock" => Scenario::LocalClock,
            "board-animation" => Scenario::BoardAnimation,
            "analysis-engine" => Scenario::AnalysisEngine,
            "analysis-stepping" => Scenario::AnalysisStepping,
            "openings-shell" => Scenario::OpeningsShell,
            "lichess-idle" => Scenario::LichessIdle,
            "lichess-game" => Scenario::LichessGame,
            "lichess-tv" => Scenario::LichessTv,
            "pages-tour" => Scenario::PagesTour,
            "local-move" => Scenario::LocalMove,
            "window-resize" => Scenario::WindowResize,
            _ => return None,
        })
    }
}

pub(crate) fn start(window: AnyWindowHandle, cx: &mut App) {
    let Some(name) = kchess_host::env::var("KCHESS_BENCH") else {
        return;
    };
    if name == "lichess-login" {
        log_in_and_quit(window, cx);
        return;
    }
    let Some(scenario) = Scenario::of(&name) else {
        eprintln!("unknown KCHESS_BENCH scenario: {name}");
        cx.quit();
        return;
    };
    let seconds = kchess_host::env::var("KCHESS_BENCH_SECONDS")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(30);
    let out =
        kchess_host::env::var("KCHESS_BENCH_OUT").unwrap_or_else(|| "kchess-bench.json".into());
    set_trace_enabled(true);
    cx.spawn(async move |cx| {
        let executor = cx.background_executor().clone();
        let timer = |after: Duration| executor.timer(after);
        window
            .update(cx, |_, window, cx| set_up(scenario, window, cx))
            .ok();
        timer(WARM_UP).await;
        let mut collector = cx.update(|cx| cx.foreground_journal().collector());
        let mut first_opens = BTreeMap::new();
        if scenario == Scenario::PagesTour {
            for (page, label) in tour() {
                let _ = collector.collect_unseen();
                let opened = std::time::Instant::now();
                window
                    .update(cx, |_, window, cx| shell::open(page, window, cx))
                    .ok();
                timer(step_every(scenario)).await;
                let mut first = Totals {
                    opening: Some((label, opened)),
                    ..Totals::default()
                };
                first.add(collector.collect_unseen().entries);
                if let Some(open) = first.opens.get(&label).and_then(|opens| opens.first()) {
                    first_opens.insert(label, open.as_secs_f64() * 1000.);
                }
            }
        }
        let mut totals = Totals::default();
        let cpu_before = cpu_time();
        let started = std::time::Instant::now();
        let length = Duration::from_secs(seconds);
        let mut ply = 0;
        let mut next_step = Duration::ZERO;
        let tick = step_every(scenario).min(DRAIN_EVERY);
        while started.elapsed() < length {
            timer(tick).await;
            let elapsed = started.elapsed();
            if elapsed >= next_step {
                next_step = elapsed + step_every(scenario);
                totals.add(collector.collect_unseen().entries);
                let stepped = std::time::Instant::now();
                window
                    .update(cx, |_, window, cx| step(scenario, &mut ply, window, cx))
                    .ok();
                if scenario == Scenario::PagesTour {
                    totals.opening = Some((tour()[(ply - 1) % tour().len()].1, stepped));
                }
                if scenario.is_input() {
                    totals.input = Some(stepped);
                }
            }
            totals.add(collector.collect_unseen().entries);
            totals.checks += 1;
            if window
                .update(cx, |_, window, _| window.is_visible())
                .unwrap_or(false)
            {
                totals.visible += 1;
            }
        }
        totals.add(collector.collect_unseen().entries);
        totals.cpu = cpu_time()
            .zip(cpu_before)
            .map(|(after, before)| after - before);
        let mut report = totals.report(&name, started.elapsed());
        if scenario == Scenario::WindowResize {
            let measured = window_settled(window, ply, cx).await;
            if let (Value::Object(report), Value::Object(measured)) = (&mut report, measured) {
                report.extend(measured);
            }
        }
        cx.update(|cx| ended(&mut report, first_opens, cx));
        let written = serde_json::to_string_pretty(&report)
            .map_err(|cause| cause.to_string())
            .and_then(|text| std::fs::write(&out, text).map_err(|cause| cause.to_string()));
        if let Err(cause) = written {
            eprintln!("could not write {out}: {cause}");
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

impl Scenario {
    fn is_input(self) -> bool {
        matches!(
            self,
            Scenario::LocalMove | Scenario::BoardAnimation | Scenario::AnalysisStepping
        )
    }
}

const WINDOW_PERCENT: u16 = 200;
const TOO_SMALL: (f32, f32) = (480., 360.);
const ROOMY: (f32, f32) = (1600., 1400.);
const SETTLE: Duration = Duration::from_secs(2);

async fn window_settled(window: AnyWindowHandle, mut ply: usize, cx: &mut AsyncApp) -> Value {
    if ply.is_multiple_of(2) {
        window
            .update(cx, |_, window, cx| {
                step(Scenario::WindowResize, &mut ply, window, cx);
            })
            .ok();
        cx.background_executor().timer(SETTLE).await;
    }
    window
        .update(cx, |_, window, cx| window_report(window, cx))
        .unwrap_or(Value::Null)
}

fn window_report(window: &mut Window, cx: &mut App) -> Value {
    use kchess_ui_nav::interface_zoom::{SMALLEST_WINDOW_AT_100, percent, smallest_window};
    let percent = percent(window, cx);
    let (width, height) = smallest_window(percent);
    let viewport = window.viewport_size();
    let content = (
        f32::from(viewport.width * window.zoom()),
        f32::from(viewport.height * window.zoom()),
    );
    let page = (f32::from(viewport.width), f32::from(viewport.height));
    let held = content.0 >= width - 0.5
        && content.1 >= height - 0.5
        && page.0 >= SMALLEST_WINDOW_AT_100.0 - 0.5
        && page.1 >= SMALLEST_WINDOW_AT_100.1 - 0.5;
    json!({
        "window_percent": percent,
        "window_asked": [TOO_SMALL.0, TOO_SMALL.1],
        "window_content": [content.0, content.1],
        "window_smallest": [width, height],
        "window_page": [page.0, page.1],
        "window_min_held": held,
    })
}

fn ended(report: &mut Value, first_opens: BTreeMap<Message, f64>, cx: &App) {
    report["page"] = json!(shell::current_page(cx).map(|page| format!("{page:?}")));
    report["account"] = json!(crate::accounts::handle(cx).read(cx).active(cx));
    report["online_moves"] = json!(crate::online::handle(cx).read(cx).moves().len());
    if !first_opens.is_empty() {
        let first_opens: BTreeMap<String, f64> = first_opens
            .into_iter()
            .map(|(page, ms)| (page.to_string(), ms))
            .collect();
        report["first_open_ms"] = json!(first_opens);
    }
    let launch = crate::launch::times(cx);
    let ms = |time: Option<Duration>| time.map(|time| time.as_secs_f64() * 1000.);
    report["launch_window_ms"] = json!(ms(launch.window));
    report["launch_ready_ms"] = json!(ms(launch.ready));
}

fn step_every(scenario: Scenario) -> Duration {
    match scenario {
        Scenario::BoardAnimation | Scenario::AnalysisStepping => Duration::from_millis(400),
        Scenario::LocalMove => Duration::from_millis(500),
        Scenario::OpeningsShell => Duration::from_millis(100),
        Scenario::PagesTour => Duration::from_secs(1),
        Scenario::WindowResize => Duration::from_secs(2),
        _ => Duration::from_secs(3600),
    }
}

fn set_up(scenario: Scenario, window: &mut Window, cx: &mut App) {
    match scenario {
        Scenario::HomeIdle => {}
        Scenario::WindowResize => {
            kchess_ui_nav::interface_zoom::choose(
                kchess_ui_nav::interface_zoom::Setting::Percent(WINDOW_PERCENT),
                window,
                cx,
            );
        }
        Scenario::LocalMove => {
            shell::open(Page::Local, window, cx);
            if let Some(local) = shell::view::<LocalPage>(cx) {
                local.update(cx, |local, cx| {
                    SessionSaver::when_read(
                        local,
                        |local, window, cx| local.replace_game(Setup::standard(), None, window, cx),
                        window,
                        cx,
                    );
                });
            }
        }
        Scenario::LocalClock => {
            shell::open(Page::Local, window, cx);
            if let Some(local) = shell::view::<LocalPage>(cx) {
                local.update(cx, |local, cx| {
                    SessionSaver::when_read(
                        local,
                        |local, window, cx| {
                            let clock = Some(kchess_domain::games::local::LocalClock::even(
                                kchess_domain::games::Clock {
                                    minutes: 5.,
                                    increment: 3.,
                                },
                            ));
                            local.replace_game(Setup::standard(), clock, window, cx);
                            local.play("e2e4", cx);
                        },
                        window,
                        cx,
                    );
                });
            }
        }
        Scenario::BoardAnimation | Scenario::AnalysisEngine | Scenario::AnalysisStepping => {
            shell::open(Page::Analysis, window, cx);
            if let Some(analysis) = shell::view::<AnalysisPage>(cx) {
                let engine = scenario != Scenario::BoardAnimation;
                crate::prefs::set(cx, ViewPreference::AnalysisInfinite(Some(engine)));
                analysis.update(cx, |analysis, cx| {
                    let line: Vec<String> = RUY_LOPEZ.iter().map(|uci| uci.to_string()).collect();
                    analysis.load_line(&line, cx);
                    if AnalysisPage::engine_on(cx) != engine {
                        analysis.toggle_engine(cx);
                    }
                    analysis.go_to_start(cx);
                });
            }
        }
        Scenario::OpeningsShell => shell::open(Page::Openings, window, cx),
        Scenario::LichessIdle | Scenario::LichessGame => shell::open(Page::Online, window, cx),
        Scenario::LichessTv => shell::open(Page::Watch, window, cx),
        Scenario::PagesTour => {}
    }
}

fn log_in_and_quit(window: AnyWindowHandle, cx: &mut App) {
    window.update(cx, |_, window, cx| sign_in(window, cx)).ok();
    cx.spawn(async move |cx| {
        for _ in 0..400 {
            if cx.update(|cx| crate::accounts::handle(cx).read(cx).active(cx).is_some()) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

fn sign_in(window: &mut Window, cx: &mut App) {
    let Ok(dir) = crate::profile::data_dir() else {
        return;
    };
    crate::accounts::handle(cx).update(cx, |accounts, cx| accounts.connect(window, cx));
    std::thread::spawn(move || {
        let opened = dir.join("opened-urls.txt");
        for _ in 0..200 {
            if let Some(url) = std::fs::read_to_string(&opened).ok().and_then(|text| {
                text.lines()
                    .find(|line| line.contains("/oauth"))
                    .map(str::to_string)
            }) {
                return_from_login(&url);
                return;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        eprintln!("the login page never opened");
    });
}

fn return_from_login(url: &str) {
    use std::io::{Read as _, Write as _};
    let query = url.split_once('?').map_or("", |(_, query)| query);
    let param = |name: &str| {
        query.split('&').find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key == name).then(|| value.replace("%3A", ":").replace("%2F", "/"))
        })
    };
    let (Some(redirect), Some(state)) = (param("redirect_uri"), param("state")) else {
        return;
    };
    let rest = redirect.trim_start_matches("http://");
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let Ok(mut socket) = std::net::TcpStream::connect(host) else {
        return;
    };
    let _ = write!(
        socket,
        "GET /{path}?code=bench&state={state} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    );
    let _ = socket.read_to_end(&mut Vec::new());
}

fn tour() -> Vec<(Page, Message)> {
    let mut pages: Vec<(Page, Message)> =
        Page::all().map(|page| (page, page.info().label)).collect();
    if let Some(only) = kchess_host::env::var("KCHESS_BENCH_TOUR") {
        let all = pages;
        pages = only
            .split(',')
            .filter_map(|label| all.iter().find(|(_, name)| *name.text() == *label).copied())
            .collect();
    }
    pages
}

fn step(scenario: Scenario, ply: &mut usize, window: &mut Window, cx: &mut App) {
    match scenario {
        Scenario::WindowResize => {
            *ply += 1;
            let asked = if *ply % 2 == 1 { TOO_SMALL } else { ROOMY };
            window.resize(size(px(asked.0), px(asked.1)));
        }
        Scenario::LocalMove => {
            if let Some(local) = shell::view::<LocalPage>(cx) {
                local.update(cx, |local, cx| {
                    if *ply == RUY_LOPEZ.len() {
                        *ply = 0;
                        local.replace_game(Setup::standard(), None, window, cx);
                    } else {
                        local.play(RUY_LOPEZ[*ply], cx);
                        *ply += 1;
                    }
                });
            }
        }
        Scenario::BoardAnimation | Scenario::AnalysisStepping => {
            if let Some(analysis) = shell::view::<AnalysisPage>(cx) {
                analysis.update(cx, |analysis, cx| {
                    if *ply == RUY_LOPEZ.len() {
                        *ply = 0;
                        analysis.go_to_start(cx);
                    } else {
                        *ply += 1;
                        analysis.forward(cx);
                    }
                });
            }
        }
        Scenario::OpeningsShell => shell::notify_shell(cx),
        Scenario::PagesTour => {
            let pages = tour();
            shell::open(pages[*ply % pages.len()].0, window, cx);
            *ply += 1;
        }
        _ => {}
    }
}

#[derive(Default)]
struct ViewTotals {
    count: u64,
    request_layout: Duration,
    prepaint: Duration,
    paint: Duration,
}

#[derive(Default)]
struct Totals {
    draws: Vec<Duration>,
    latencies: Vec<Duration>,
    request_layout: Duration,
    prepaint: Duration,
    paint: Duration,
    busy: Duration,
    lost: u64,
    checks: u64,
    visible: u64,
    cpu: Option<Duration>,
    views: BTreeMap<&'static str, ViewTotals>,
    opening: Option<(Message, std::time::Instant)>,
    opens: BTreeMap<Message, Vec<Duration>>,
    input: Option<std::time::Instant>,
    inputs: Vec<Duration>,
}

fn ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.
}

fn ranked_ms(sorted: &[Duration], p: f64) -> Option<f64> {
    let last = sorted.len().checked_sub(1)?;
    Some(ms(sorted[(last as f64 * p).round() as usize]))
}

impl Totals {
    fn add(&mut self, entries: Vec<ForegroundJournalEntry>) {
        for entry in entries {
            let event = match entry {
                ForegroundJournalEntry::Event(event) => event,
                ForegroundJournalEntry::Discontinuity { lost } => {
                    self.lost += lost;
                    continue;
                }
                _ => continue,
            };
            match event {
                ForegroundEvent::Draw(frame) => {
                    self.draws.push(frame.draw_duration());
                    self.latencies.extend(frame.dirty_to_draw_duration());
                    if let Some(input) = self.input.take() {
                        self.inputs
                            .push(frame.draw_end.saturating_duration_since(input));
                    }
                    if let Some((page, opened)) = self.opening.take() {
                        let open = frame.draw_end.saturating_duration_since(opened);
                        self.opens.entry(page).or_default().push(open);
                    }
                    self.request_layout += frame.phases.request_layout;
                    self.prepaint += frame.phases.prepaint;
                    self.paint += frame.phases.paint;
                    self.busy += event.duration();
                }
                ForegroundEvent::View(view) => {
                    let name = view.name.rsplit("::").next().unwrap_or(view.name);
                    let totals = self.views.entry(name).or_default();
                    match view.phase {
                        ViewPhase::RequestLayout => {
                            totals.count += 1;
                            totals.request_layout += view.self_duration;
                        }
                        ViewPhase::Prepaint => totals.prepaint += view.self_duration,
                        ViewPhase::Paint => totals.paint += view.self_duration,
                    }
                }
                ForegroundEvent::SmallPolls(flush) => self.busy += flush.summary.total,
                _ => self.busy += event.duration(),
            }
        }
    }

    fn report(mut self, scenario: &str, length: Duration) -> Value {
        let seconds = length.as_secs_f64();
        self.draws.sort();
        let draw_total: Duration = self.draws.iter().sum();
        self.latencies.sort();
        let views: serde_json::Map<String, Value> = self
            .views
            .iter()
            .map(|(name, view)| {
                (
                    name.to_string(),
                    json!({
                        "renders_over_floor_per_s": view.count as f64 / seconds,
                        "request_layout_ms_per_s": ms(view.request_layout) / seconds,
                        "prepaint_ms_per_s": ms(view.prepaint) / seconds,
                        "paint_ms_per_s": ms(view.paint) / seconds,
                    }),
                )
            })
            .collect();
        self.inputs.sort();
        let mut opens: Vec<Duration> = self.opens.values().flatten().copied().collect();
        opens.sort();
        let page_open_ms: serde_json::Map<String, Value> = self
            .opens
            .iter_mut()
            .map(|(page, times)| {
                times.sort();
                (page.to_string(), json!(ms(times[times.len() / 2])))
            })
            .collect();
        json!({
            "scenario": scenario,
            "page_open_ms_p50": ranked_ms(&opens, 0.5),
            "page_open_ms_p95": ranked_ms(&opens, 0.95),
            "page_open_ms": page_open_ms,
            "seconds": seconds,
            "draws_per_s": self.draws.len() as f64 / seconds,
            "draw_ms_p50": ranked_ms(&self.draws, 0.5).unwrap_or(0.),
            "draw_ms_p95": ranked_ms(&self.draws, 0.95).unwrap_or(0.),
            "draw_ms_max": ranked_ms(&self.draws, 1.).unwrap_or(0.),
            "draw_ms_per_s": ms(draw_total) / seconds,
            "latency_ms_p50": ranked_ms(&self.latencies, 0.5).unwrap_or(0.),
            "latency_ms_p95": ranked_ms(&self.latencies, 0.95).unwrap_or(0.),
            "input_to_frame_ms_p50": ranked_ms(&self.inputs, 0.5),
            "input_to_frame_ms_p95": ranked_ms(&self.inputs, 0.95),
            "request_layout_ms_per_s": ms(self.request_layout) / seconds,
            "prepaint_ms_per_s": ms(self.prepaint) / seconds,
            "paint_ms_per_s": ms(self.paint) / seconds,
            "main_thread_busy_fraction": self.busy.as_secs_f64() / seconds,
            "process_cpu_fraction": self.cpu.map(|cpu| cpu.as_secs_f64() / seconds),
            "max_rss_mib": max_rss_mib(),
            "journal_entries_lost": self.lost,
            "visible_fraction": self.visible as f64 / self.checks.max(1) as f64,
            "views": views,
        })
    }
}

#[cfg(target_os = "macos")]
fn cpu_time() -> Option<Duration> {
    use nix::sys::time::TimeValLike as _;
    let usage = nix::sys::resource::getrusage(nix::sys::resource::UsageWho::RUSAGE_SELF).ok()?;
    let micros = usage.user_time().num_microseconds() + usage.system_time().num_microseconds();
    Some(Duration::from_micros(u64::try_from(micros).ok()?))
}

#[cfg(not(target_os = "macos"))]
fn cpu_time() -> Option<Duration> {
    None
}

#[cfg(target_os = "macos")]
fn max_rss_mib() -> Option<f64> {
    let usage = nix::sys::resource::getrusage(nix::sys::resource::UsageWho::RUSAGE_SELF).ok()?;
    Some(usage.max_rss() as f64 / (1024. * 1024.))
}

#[cfg(not(target_os = "macos"))]
fn max_rss_mib() -> Option<f64> {
    None
}
