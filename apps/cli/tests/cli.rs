#![allow(
    clippy::disallowed_types,
    reason = "tests write their fixtures as JSON"
)]
#![allow(
    clippy::disallowed_methods,
    reason = "a test waits for the programs it runs, on its own thread (allowed: some platforms run none)"
)]

use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

fn kchess_cli_without_environment_engines() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kchess-cli"));
    command
        .env_remove("KCHESS_ENGINE_PATH")
        .env_remove("KCHESS_VARIANT_ENGINE_PATH");
    command
}

fn confined_to_profile<'a>(command: &'a mut Command, profile: &std::path::Path) -> &'a mut Command {
    command
        .env("KCHESS_USER_DATA_DIR", profile)
        .env_remove("KCHESS_SERVICE_BINARY")
}

fn cli(profile: &std::path::Path, args: &[&str], input: &str) -> Output {
    let mut command = kchess_cli_without_environment_engines();
    command
        .args(["--embedded", "--no-credentials", "--data-dir"])
        .arg(profile)
        .args(args);
    answered(confined_to_profile(&mut command, profile), input)
}

fn answered(command: &mut Command, input: &str) -> Output {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("kchess-cli starts");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input.as_bytes())
        .expect("input");
    child.wait_with_output().expect("kchess-cli finishes")
}

fn lines(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("a JSON line"))
        .collect()
}

#[test]
fn a_local_game_is_played_through_stdin_and_kept_in_the_library() {
    let profile = tempfile::tempdir().expect("profile");
    let played = cli(
        profile.path(),
        &["local"],
        "e2e4\nzzzz\ne7e5\n\nstatus\nundo\ndraw\nnew\nf2f4\nresign\nquit\n",
    );
    assert!(played.status.success(), "{played:?}");
    let states = lines(&played);
    let moves: Vec<Value> = states.iter().map(|state| state["moves"].clone()).collect();
    assert_eq!(
        moves,
        [
            json!([]),
            json!(["e2e4"]),
            json!(["e2e4"]),
            json!(["e2e4", "e7e5"]),
            json!(["e2e4", "e7e5"]),
            json!(["e2e4"]),
            json!(["e2e4"]),
            json!([]),
            json!(["f2f4"]),
            json!(["f2f4"]),
        ]
    );
    assert_eq!(states[6]["result"]["reason"], json!("Draw agreed"));
    assert_eq!(
        states[9]["result"],
        json!({ "winner": "white", "reason": "Black resigned" })
    );
    assert!(String::from_utf8_lossy(&played.stderr).contains("Illegal move or game unavailable."));

    let library = cli(profile.path(), &["library"], "");
    assert!(library.status.success(), "{library:?}");
    let library = &lines(&library)[0];
    let games = library["games"].as_array().expect("games");
    assert_eq!(games.len(), 2);
    assert_eq!(
        (games[0]["result"].clone(), games[0]["moves"].clone()),
        (json!("1-0"), json!(["f2f4"]))
    );
    assert_eq!(games[1]["result"], json!("1/2-1/2"));
    assert!(games.iter().all(|game| game["source"] == json!("board")));

    let called = cli(profile.path(), &["call", "loadData"], "");
    assert!(called.status.success(), "{called:?}");
    assert!(lines(&called)[0].is_object());
    let arguments = profile.path().join("arguments.json");
    std::fs::write(&arguments, "[]").expect("arguments");
    let from_file = cli(
        profile.path(),
        &[
            "call",
            "library",
            "--args-file",
            &arguments.to_string_lossy(),
        ],
        "",
    );
    assert_eq!(
        lines(&from_file)[0]["games"].as_array().map(Vec::len),
        Some(2)
    );
    let status = cli(profile.path(), &["status"], "");
    assert!(status.status.success(), "{status:?}");
    assert!(lines(&status)[0].get("engine").is_some());
    assert_eq!(lines(&status)[0]["onlineGame"]["phase"], "idle");
}

#[test]
fn a_scratch_profile_keeps_its_own_engine() {
    let home = tempfile::tempdir().expect("home");
    let profile = tempfile::tempdir().expect("profile");
    let output = kchess_cli_without_environment_engines()
        .args(["--embedded", "--no-credentials", "--data-dir"])
        .arg(profile.path())
        .arg("status")
        .env_remove("KCHESS_USER_DATA_DIR")
        .env_remove("KCHESS_SERVICE_BINARY")
        .env("HOME", home.path())
        .env("USERPROFILE", home.path())
        .output()
        .expect("kchess-cli finishes");
    assert!(output.status.success(), "{output:?}");
    let status = &lines(&output)[0];
    let managed = std::path::PathBuf::from(
        status["engine"]["managed"]["path"]
            .as_str()
            .expect("the managed engine's path"),
    );
    assert!(
        managed.starts_with(profile.path()),
        "{} is outside {}",
        managed.display(),
        profile.path().display()
    );
    assert!(
        !home.path().join(".kchess").exists(),
        "the person's engines were touched"
    );
}

#[cfg(unix)]
fn scripted_engine() -> std::path::PathBuf {
    scripted_engine_in("quick")
}

#[cfg(unix)]
fn scripted_engine_in(mode: &str) -> std::path::PathBuf {
    let fake = kchess_testkit::build::workspace_binary("kchess-core", "kchess-fake-uci")
        .expect("the scripted engine builds");
    let target = fake.path().parent().expect("target folder").to_path_buf();
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let folder = target.join(format!("cli-engine-{mode}-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("engine folder");
    let copy = folder.join(format!("engine-{mode}"));
    fake.copy_to(&copy).expect("copy the scripted engine");
    copy
}

#[cfg(unix)]
#[test]
fn analyze_streams_until_its_search_ends() {
    let profile = tempfile::tempdir().expect("profile");
    let engine = scripted_engine();
    let mut command = kchess_cli_without_environment_engines();
    command
        .args(["--embedded", "--no-credentials", "--data-dir"])
        .arg(profile.path())
        .arg("--engine")
        .arg(&engine)
        .args(["analyze", "startpos"]);
    let output = confined_to_profile(&mut command, profile.path())
        .stdin(Stdio::null())
        .output()
        .expect("kchess-cli finishes");
    assert!(output.status.success(), "{output:?}");
    let updates: Vec<Value> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(|line| serde_json::from_str(line).expect("an analysis update"))
        .collect();
    assert_eq!(updates[0]["lines"][0]["pv"][0], "e2e4", "{updates:?}");
    let last = updates.last().expect("an update");
    assert_eq!(last["done"], true, "{last}");
    let _ = std::fs::remove_dir_all(engine.parent().expect("engine folder"));
}

#[cfg(unix)]
#[test]
fn a_resumed_game_is_still_played_by_its_opponent() {
    let profile = tempfile::tempdir().expect("profile");
    let engine = scripted_engine_in("human");
    let saved = json!(["computer", {
        "moves": [], "ply": 0, "level": "club", "color": "black", "resigned": false,
        "setup": {
            "variant": "standard",
            "fen": "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 2"
        },
        "clock": null, "times": null, "flagged": null, "people": 1600
    }]);
    let kept = cli(
        profile.path(),
        &["call", "saveSession", &saved.to_string()],
        "",
    );
    assert!(kept.status.success(), "{kept:?}");
    let engine_path = engine.to_string_lossy();
    let play = |words: &[&str], input: &str| {
        let mut args = vec!["--engine", &*engine_path, "play"];
        args.extend(words);
        let played = cli(profile.path(), &args, input);
        (
            String::from_utf8_lossy(&played.stdout).into_owned(),
            String::from_utf8_lossy(&played.stderr).into_owned(),
        )
    };

    let (told, errors) = play(&[], "pgn\nquit\n");
    assert!(told.contains("Players rated 1600: "), "{told}{errors}");
    assert!(!told.contains("Stockfish"), "{told}");
    assert!(told.contains(r#"[White \"Players rated 1600\"]"#), "{told}");
    let asked = std::fs::read_to_string(engine.with_extension("log")).expect("the engine's log");
    assert!(asked.contains("MultiPV value 5"), "{asked}");

    let (_, refused) = play(&["expert"], "quit\n");
    assert!(refused.contains("A game is in progress"), "{refused}");

    let (told, errors) = play(&[], "resign\nquit\n");
    assert!(told.contains("core-you-resigned"), "{told}{errors}");
    let (told, errors) = play(&["expert"], "quit\n");
    assert!(told.contains("Stockfish: "), "{told}{errors}");
    let library = cli(profile.path(), &["library"], "");
    let games = lines(&library)[0]["games"].clone();
    let whites: Vec<&Value> = games
        .as_array()
        .expect("games")
        .iter()
        .map(|game| &game["white"])
        .collect();
    assert_eq!(whites, ["Stockfish (Expert)", "Players rated 1600"]);
    let _ = std::fs::remove_dir_all(engine.parent().expect("engine folder"));
}

#[test]
fn the_help_names_every_command_as_it_always_has() {
    let profile = tempfile::tempdir().expect("a scratch profile");
    let output = cli(profile.path(), &["help"], "");
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n"),
        include_str!("help.golden").replace("\r\n", "\n")
    );
}

#[test]
fn a_mistyped_command_fails_and_names_the_one_meant() {
    let profile = tempfile::tempdir().expect("a scratch profile");
    let output = cli(profile.path(), &["statsu"], "");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("Unknown command: statsu. Did you mean status?")
    );
}

fn without_slow_storage_warnings(printed: &str) -> String {
    printed
        .split_inclusive('\n')
        .filter(|line| !line.contains("] Slow storage call: "))
        .collect()
}

#[test]
fn a_slow_disk_changes_nothing_else_a_command_prints() {
    let printed = "[db] Slow storage call: caller=library.rs:224 durationMs=542\n\
                   [db] Another warning.\nIllegal move or game unavailable.\n";
    assert_eq!(
        without_slow_storage_warnings(printed),
        "[db] Another warning.\nIllegal move or game unavailable.\n"
    );
}

#[test]
fn a_shared_core_prints_what_an_embedded_one_does() {
    let programs = tempfile::tempdir().expect("programs");
    let service =
        kchess_testkit::build::own_copy("kchess-service", "kchess-service", programs.path())
            .expect("the service builds");
    let runtime = tempfile::tempdir().expect("runtime");
    let profile = tempfile::tempdir().expect("profile");
    let shared = |args: &[&str], input: &str| {
        let mut command = kchess_cli_without_environment_engines();
        command
            .args(["--no-credentials", "--data-dir"])
            .arg(profile.path())
            .args(args)
            .env("KCHESS_USER_DATA_DIR", profile.path())
            .env("KCHESS_CORE_MODE", "service")
            .env("KCHESS_SERVICE_BINARY", &service)
            .env("KCHESS_RUNTIME_DIR", runtime.path());
        answered(&mut command, input)
    };
    let game = "new\ne2e4\nzzzz\ne7e5\nundo\ndraw\nquit\n";
    let commands: [&[&str]; 8] = [
        &["library"],
        &["status"],
        &["call", "loadData"],
        &["notifications"],
        &["db", "list"],
        &["opening", "e4 e5 Nf3"],
        &["position", "startpos"],
        &["call", "noSuchMethod"],
    ];
    let printed = |output: &Output| {
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            without_slow_storage_warnings(&String::from_utf8_lossy(&output.stderr)),
        )
    };

    cli(profile.path(), &["local"], game);
    let embedded_game = cli(profile.path(), &["local"], game);
    assert!(embedded_game.status.success(), "{embedded_game:?}");
    index_finished_games(profile.path());
    let indexed = cli(profile.path(), &["db", "list"], "");
    assert_eq!(lines(&indexed)[0]["databases"][0]["games"], 2);
    let embedded = commands.map(|args| printed(&cli(profile.path(), args, "")));

    let from_shared = commands.map(|args| printed(&shared(args, "")));
    let info = kchess_service::discovery::read_info(profile.path());
    assert!(info.is_some(), "the commands went through the service");
    for ((args, embedded), shared) in commands.iter().zip(embedded).zip(from_shared) {
        assert_eq!(shared, embedded, "{args:?}");
    }
    assert_eq!(printed(&shared(&["local"], game)), printed(&embedded_game));

    let stopping = std::time::Instant::now();
    while kchess_service::discovery::read_info(profile.path()).is_some() {
        assert!(
            stopping.elapsed() < std::time::Duration::from_secs(30),
            "the service stops when idle"
        );
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn index_finished_games(profile: &std::path::Path) {
    use kchess_core::{Config, Core};
    use kchess_core_base::test_host::TestHost;

    kchess_service::core_runtime()
        .expect("runtime")
        .block_on(async {
            let core =
                Core::open(Config::new(profile.to_path_buf()), TestHost::quiet()).expect("profile");
            core.call("library", vec![])
                .await
                .expect("start the games keeper");
            core.own_games_settled_for_tests().await;
            core.close().await;
        });
}
