use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::util::{Result, say};

const SCENARIOS: [&str; 12] = [
    "home-idle",
    "local-clock",
    "board-animation",
    "analysis-engine",
    "analysis-stepping",
    "openings-shell",
    "lichess-idle",
    "lichess-game",
    "lichess-tv",
    "pages-tour",
    "local-move",
    "window-resize",
];

const METRICS: [&str; 16] = [
    "draws_per_s",
    "latency_ms_p50",
    "latency_ms_p95",
    "draw_ms_p50",
    "draw_ms_p95",
    "draw_ms_per_s",
    "main_thread_busy_fraction",
    "process_cpu_fraction",
    "max_rss_mib",
    "journal_entries_lost",
    "page_open_ms_p50",
    "page_open_ms_p95",
    "input_to_frame_ms_p50",
    "input_to_frame_ms_p95",
    "launch_window_ms",
    "launch_ready_ms",
];

const BUDGETS: [(&str, f64); 4] = [
    ("launch_window_ms", 500.),
    ("launch_ready_ms", 2000.),
    ("input_to_frame_ms_p95", 50.),
    ("page_open_ms_p95", 100.),
];

struct Options {
    builds: Vec<(String, PathBuf)>,
    runs: usize,
    seconds: u64,
    scenarios: Vec<String>,
    out: Option<PathBuf>,
    fail_above: Option<f64>,
    budgets: bool,
}

const GATED: [(&str, f64); 2] = [("draw_ms_p50", 1.), ("main_thread_busy_fraction", 0.1)];

fn options(args: &[String]) -> Result<Options> {
    let mut options = Options {
        builds: Vec::new(),
        runs: 5,
        seconds: 30,
        scenarios: SCENARIOS.iter().map(|name| name.to_string()).collect(),
        out: None,
        fail_above: None,
        budgets: false,
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value."))
        };
        match arg.as_str() {
            "--build" => {
                let build = value()?;
                let (label, path) = build.split_once('=').ok_or("--build is label=binary.")?;
                options
                    .builds
                    .push((label.to_string(), PathBuf::from(path)));
            }
            "--runs" => options.runs = value()?.parse().map_err(|_| "--runs is a count.")?,
            "--seconds" => {
                options.seconds = value()?.parse().map_err(|_| "--seconds is a count.")?
            }
            "--scenarios" => {
                options.scenarios = value()?.split(',').map(str::to_string).collect();
            }
            "--out" => options.out = Some(PathBuf::from(value()?)),
            "--budgets" => options.budgets = true,
            "--fail-above" => {
                let ratio: f64 = value()?.parse().map_err(|_| "--fail-above is a ratio.")?;
                if ratio <= 1. {
                    return Err("--fail-above is a ratio over 1.".into());
                }
                options.fail_above = Some(ratio);
            }
            other => return Err(format!("Unknown bench option {other}.")),
        }
    }
    if options.builds.is_empty() {
        return Err("Name at least one --build label=binary.".into());
    }
    Ok(options)
}

pub fn run(args: &[String]) -> Result {
    let options = options(args)?;
    let engine = crate::app::engine()?;
    let mut results: Vec<Value> = Vec::new();
    for run in 1..=options.runs {
        for scenario in &options.scenarios {
            let mut builds: Vec<&(String, PathBuf)> = options.builds.iter().collect();
            if run % 2 == 1 {
                builds.reverse();
            }
            for (label, binary) in builds {
                say(&format!("run {run}: {scenario} on {label}"));
                let report = measure(binary, scenario, options.seconds, &engine)?;
                if report["visible_fraction"].as_f64().unwrap_or(1.) < 1. {
                    say(&format!(
                        "  left out: the window was covered ({label}, run {run})"
                    ));
                    continue;
                }
                say(&format!(
                    "  ended on {} as {}, {} moves in the online game",
                    report["page"], report["account"], report["online_moves"]
                ));
                results.push(json!({ "build": label, "run": run, "report": report }));
            }
        }
    }
    if let Some(out) = &options.out {
        let text = serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?;
        std::fs::write(out, text).map_err(|e| format!("Could not write {}: {e}", out.display()))?;
    }
    print!("{}", summary(&options, &results));
    judged(&options, &results)
}

fn judged(options: &Options, results: &[Value]) -> Result {
    let unmeasured = unmeasured(options, results);
    if !unmeasured.is_empty() {
        return Err(format!(
            "Every run was left out, as the window was covered:\n  {}",
            unmeasured.join("\n  ")
        ));
    }
    gate(options, results)?;
    within_budgets(options, results)
}

fn unmeasured(options: &Options, results: &[Value]) -> Vec<String> {
    let measured = |label: &str, scenario: &str| {
        results
            .iter()
            .any(|r| r["build"] == label && r["report"]["scenario"] == scenario)
    };
    options
        .scenarios
        .iter()
        .flat_map(|scenario| {
            options
                .builds
                .iter()
                .map(move |(label, _)| (scenario, label))
        })
        .filter(|(scenario, label)| !measured(label, scenario))
        .map(|(scenario, label)| format!("{scenario} on {label}"))
        .collect()
}

fn within_budgets(options: &Options, results: &[Value]) -> Result {
    let over = over_budget(options, results);
    if over.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} is over its budgets or under its smallest window:\n  {}",
        options.builds[0].0,
        over.join("\n  ")
    ))
}

fn over_budget(options: &Options, results: &[Value]) -> Vec<String> {
    let label = &options.builds[0].0;
    let mut over = Vec::new();
    for result in results.iter().filter(|r| r["build"] == label.as_str()) {
        let report = &result["report"];
        if report["window_min_held"] == false {
            over.push(format!(
                "{} run {}: asked for {} at {}%, the window's content was {} against its smallest {}",
                report["scenario"].as_str().unwrap_or_default(),
                result["run"],
                report["window_asked"],
                report["window_percent"],
                report["window_content"],
                report["window_smallest"]
            ));
        }
    }
    for scenario in &options.scenarios {
        for (metric, budget) in BUDGETS.into_iter().filter(|_| options.budgets) {
            let figure = median(
                results
                    .iter()
                    .filter(|r| {
                        r["build"] == label.as_str() && r["report"]["scenario"] == scenario.as_str()
                    })
                    .filter_map(|r| r["report"][metric].as_f64())
                    .collect(),
            );
            if let Some(figure) = figure.filter(|figure| *figure > budget) {
                over.push(format!(
                    "{scenario} {metric}: {figure:.1} ms, over its {budget:.0} ms"
                ));
            }
        }
    }
    over
}

fn gate(options: &Options, results: &[Value]) -> Result {
    let Some(ratio) = options.fail_above else {
        return Ok(());
    };
    let found = regressions(options, results, ratio);
    if found.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Frames cost more on {} than on {}:\n  {}",
        options.builds[0].0,
        options.builds[options.builds.len() - 1].0,
        found.join("\n  ")
    ))
}

fn regressions(options: &Options, results: &[Value], ratio: f64) -> Vec<String> {
    let (new, base) = (
        &options.builds[0].0,
        &options.builds[options.builds.len() - 1].0,
    );
    let figure = |label: &str, scenario: &str, metric: &str| {
        median(
            results
                .iter()
                .filter(|r| r["build"] == label && r["report"]["scenario"] == scenario)
                .filter_map(|r| r["report"][metric].as_f64())
                .collect(),
        )
    };
    let mut found = Vec::new();
    for scenario in &options.scenarios {
        for label in [new, base] {
            if figure(label, scenario, "draws_per_s").is_some_and(|draws| draws <= 0.) {
                found.push(format!("{scenario}: drew no frames on {label}"));
            }
        }
        for (metric, least) in GATED {
            match (
                figure(new, scenario, metric),
                figure(base, scenario, metric),
            ) {
                (Some(now), Some(was)) if now > was * ratio && now - was > least => {
                    found.push(format!(
                        "{scenario} {metric}: {now:.3} against {was:.3} (×{:.2})",
                        now / was
                    ))
                }
                (Some(_), Some(_)) => {}
                _ => found.push(format!("{scenario} {metric}: not measured on both builds")),
            }
        }
    }
    found
}

fn lichess_script(scenario: &str) -> Option<kchess_standin::lichess::Script> {
    use kchess_standin::lichess::Script;
    match scenario {
        "lichess-idle" | "pages-tour" => Some(Script::Idle),
        "lichess-game" => Some(Script::Game),
        "lichess-tv" => Some(Script::Tv),
        _ => None,
    }
}

fn measure(binary: &Path, scenario: &str, seconds: u64, engine: &Path) -> Result<Value> {
    let profile = tempfile::tempdir().map_err(|e| format!("No temporary profile: {e}"))?;
    let out = profile.path().join("bench.json");
    let lichess = lichess_script(scenario)
        .map(kchess_standin::lichess::bench)
        .transpose()
        .map_err(|e| format!("No port for the stand-in Lichess: {e}"))?;
    let app = |bench: &str| {
        let mut command = Command::new(binary);
        if let Some(lichess) = &lichess {
            command
                .env("KCHESS_STORE_DEBUG", "1")
                .env("KCHESS_TEST_LICHESS_BASE", lichess.base());
        }
        command
            .env("KCHESS_USER_DATA_DIR", profile.path().join("profile"))
            .env("KCHESS_ENGINE_PATH", engine)
            .env("KCHESS_BENCH", bench);
        command
    };
    if lichess.is_some() {
        run_app(
            &mut app("lichess-login"),
            "lichess-login",
            HUNG_AFTER_SCENARIO,
        )?;
    }
    run_app(
        app(scenario)
            .env("KCHESS_BENCH_SECONDS", seconds.to_string())
            .env("KCHESS_BENCH_OUT", &out),
        scenario,
        Duration::from_secs(seconds) + HUNG_AFTER_SCENARIO,
    )?;
    if let Some(lichess) = &lichess {
        for path in lichess.unknown() {
            say(&format!("  Lichess stand-in has no answer for {path}"));
        }
    }
    let text = std::fs::read_to_string(&out)
        .map_err(|e| format!("{} wrote no report for {scenario}: {e}", binary.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("An unreadable report for {scenario}: {e}"))
}

const HUNG_AFTER_SCENARIO: Duration = Duration::from_secs(120);

fn run_app(command: &mut Command, scenario: &str, limit: Duration) -> Result {
    let binary = PathBuf::from(command.get_program());
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", binary.display()))?;
    let started = Instant::now();
    loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("Could not wait for {}: {e}", binary.display()))?
        {
            if !status.success() {
                return Err(format!(
                    "{} failed during {scenario} ({status})",
                    binary.display()
                ));
            }
            return Ok(());
        }
        if started.elapsed() >= limit {
            child.kill().ok();
            child.wait().ok();
            return Err(format!(
                "{} was still running after {} s and was stopped. Was it built with `--features bench`?",
                binary.display(),
                limit.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(100).min(limit));
    }
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.len() {
        0 => None,
        n if n % 2 == 1 => Some(values[middle]),
        _ => Some((values[middle - 1] + values[middle]) / 2.),
    }
}

fn summary(options: &Options, results: &[Value]) -> String {
    let mut text = String::new();
    for scenario in &options.scenarios {
        text.push_str(&format!("\n{scenario}\n"));
        for metric in METRICS {
            let medians: Vec<Option<f64>> = options
                .builds
                .iter()
                .map(|(label, _)| {
                    median(
                        results
                            .iter()
                            .filter(|result| {
                                result["build"] == label.as_str()
                                    && result["report"]["scenario"] == scenario.as_str()
                            })
                            .filter_map(|result| result["report"][metric].as_f64())
                            .collect(),
                    )
                })
                .collect();
            text.push_str(&format!("  {metric:<27}"));
            text.push_str(&row(options, &medians));
        }
        page_opens(
            &mut text,
            options,
            results,
            scenario,
            "first_open_ms",
            "first",
        );
        page_opens(
            &mut text,
            options,
            results,
            scenario,
            "page_open_ms",
            "open",
        );
    }
    text
}

fn page_opens(
    text: &mut String,
    options: &Options,
    results: &[Value],
    scenario: &str,
    key: &str,
    title: &str,
) {
    let mut pages: Vec<String> = Vec::new();
    for result in results
        .iter()
        .filter(|r| r["report"]["scenario"] == scenario)
    {
        for page in result["report"][key]
            .as_object()
            .into_iter()
            .flat_map(|pages| pages.keys())
        {
            if !pages.contains(page) {
                pages.push(page.clone());
            }
        }
    }
    for page in pages {
        text.push_str(&format!("  {title} {page:<22}"));
        let medians: Vec<Option<f64>> = options
            .builds
            .iter()
            .map(|(label, _)| {
                median(
                    results
                        .iter()
                        .filter(|r| {
                            r["build"] == label.as_str() && r["report"]["scenario"] == scenario
                        })
                        .filter_map(|r| r["report"][key][page.as_str()].as_f64())
                        .collect(),
                )
            })
            .collect();
        text.push_str(&row(options, &medians));
    }
}

fn row(options: &Options, medians: &[Option<f64>]) -> String {
    let mut text = String::new();
    for ((label, _), value) in options.builds.iter().zip(medians) {
        match value {
            Some(value) => text.push_str(&format!("  {label}={value:>9.3}")),
            None => text.push_str(&format!("  {label}=        -")),
        }
    }
    if let (Some(Some(first)), Some(Some(last))) = (medians.first(), medians.last())
        && medians.len() > 1
        && *last != 0.
    {
        text.push_str(&format!("  ×{:.2}", first / last));
    }
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_login_stops_the_benchmark_before_it_reads_a_report() {
        let executable = std::env::current_exe().unwrap();
        let failure = run_app(
            Command::new(executable).arg("--invalid-test-option"),
            "lichess-login",
            Duration::from_secs(10),
        )
        .unwrap_err();
        assert!(failure.contains("failed during lichess-login"), "{failure}");
    }

    fn two_builds() -> Options {
        Options {
            builds: vec![("main".into(), "a".into()), ("base".into(), "b".into())],
            runs: 1,
            seconds: 1,
            scenarios: vec!["analysis-stepping".into()],
            out: None,
            fail_above: Some(2.),
            budgets: false,
        }
    }

    #[test]
    fn a_launch_or_a_move_over_its_budget_fails() {
        let options = Options {
            scenarios: vec!["local-move".into()],
            budgets: true,
            ..two_builds()
        };
        let run = |window: f64, ready: f64, input: f64| {
            json!({
                "build": "main",
                "report": {"scenario": "local-move", "launch_window_ms": window,
                    "launch_ready_ms": ready, "input_to_frame_ms_p95": input}
            })
        };
        assert!(within_budgets(&options, &[run(120., 900., 18.)]).is_ok());
        assert_eq!(
            over_budget(&options, &[run(800., 900., 70.)]),
            [
                "local-move launch_window_ms: 800.0 ms, over its 500 ms",
                "local-move input_to_frame_ms_p95: 70.0 ms, over its 50 ms",
            ]
        );
        let unasked = Options {
            budgets: false,
            ..options
        };
        assert!(within_budgets(&unasked, &[run(800., 9000., 70.)]).is_ok());
    }

    #[test]
    fn a_window_smaller_than_its_interface_size_allows_fails_the_run() {
        let options = Options {
            scenarios: vec!["window-resize".into()],
            budgets: false,
            ..two_builds()
        };
        let run = |content: [f64; 2]| {
            json!({
                "build": "main", "run": 1,
                "report": {"scenario": "window-resize", "window_percent": 200,
                    "window_asked": [480., 360.], "window_content": content,
                    "window_smallest": [1280., 1240.],
                    "window_min_held": content[0] >= 1280. && content[1] >= 1240.}
            })
        };
        assert!(within_budgets(&options, &[run([1280., 1240.])]).is_ok());
        assert!(within_budgets(&options, &[run([480., 360.])]).is_err());
        assert_eq!(
            over_budget(&options, &[run([480., 360.])]),
            [
                "window-resize run 1: asked for [480.0,360.0] at 200%, the window's content was \
              [480.0,360.0] against its smallest [1280.0,1240.0]"
            ]
        );
    }

    #[test]
    fn a_scenario_whose_every_run_was_left_out_fails_the_benchmark() {
        let options = Options {
            fail_above: None,
            ..two_builds()
        };
        let run =
            |build: &str| json!({ "build": build, "report": {"scenario": "analysis-stepping"} });
        assert!(judged(&options, &[run("main"), run("base")]).is_ok());
        assert_eq!(
            judged(&options, &[run("base")]).unwrap_err(),
            "Every run was left out, as the window was covered:\n  analysis-stepping on main"
        );
        assert!(judged(&options, &[]).is_err());
    }
}
