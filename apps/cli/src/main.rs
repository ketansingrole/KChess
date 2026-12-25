#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;

mod core;
mod db;
mod play;
mod puzzle;
mod review;
mod wait;

use kchess_contracts::calls;
use kchess_contracts::check::{EnginePath, Fen, GameId, LichessId, NotificationId, StudyId};
use kchess_contracts::types::{
    AnalysisReason, AnalysisRequest, AnalysisRequestFields, LookupOptions, LookupOptionsFields,
    PositionLookupKind, WatchPhase, WatchTarget, WatchTargetFields,
};
use kchess_domain::variant::Variant;
use std::path::PathBuf;
use std::process::ExitCode;

use crate::core::{Browser, CoreClient, CoreEvent, Options};
use crate::wait::{Next, Wait};

macro_rules! commands {
    ($($variant:ident $name:literal [$($alias:literal),*] {
        $($usage:literal => $about:literal,)+
    })+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Command { $($variant,)+ }

        const COMMANDS: &[Spec] = &[$(Spec {
            command: Command::$variant,
            name: $name,
            aliases: &[$($alias),*],
            forms: &[$(($usage, $about)),+],
        },)+];
    };
}

struct Spec {
    command: Command,
    name: &'static str,
    aliases: &'static [&'static str],
    forms: &'static [(&'static str, &'static str)],
}

commands! {
    Library "library" [] {
        "" => "Print the library as JSON",
    }
    Status "status" [] {
        "" => "Print account, engine and online game status",
    }
    Login "login" [] {
        "" => "Connect a Lichess account in your browser",
    }
    Call "call" [] {
        "<method> '[arguments]'" => "Invoke any CoreApi method (JSON argument array)",
        "<method> --args-file <path>" => "Read arguments from a JSON file",
    }
    Analyze "analyze" [] {
        "[--variant name] <fen|startpos|moves>" => "Stream engine analysis as JSON lines until Ctrl-C",
    }
    Play "play" [] {
        "[level] [white|black|random] [variant] [--fen FEN]" => "Play Stockfish; type moves in SAN or UCI",
    }
    Local "local" [] {
        "[variant] [--fen FEN]" => "Play over the board (chess960, crazyhouse, atomic…)",
    }
    Puzzle "puzzle" [] {
        "[id|link]" => "Solve the daily puzzle, or that one (hint, solution)",
    }
    Pgn "pgn" [] {
        "<link>" => "Print a Lichess game's PGN, or a public study chapter's",
    }
    Review "review" [] {
        "<link|file|moves>" => "Review a game with the engine: accuracy and faulted moves",
    }
    Explore "explore" [] {
        "[masters|opening|tablebase] [--variant name] <fen|startpos|moves>" => "Look a position up (the tablebase for 7 pieces or fewer; Atomic and Antichess too)",
        "database <id> <fen|startpos|moves>" => "Look a position up in a game database on this computer",
    }
    Db "db" ["database"] {
        "[list]" => "List the game databases on this computer as JSON",
        "import <file> [--into id] [--name name]" => "Import a .pgn, .pgn.zst, .pgn.bz2, .zip or .7z file into a new database, or into one",
        "broadcasts [--months n]" => "Download the games Lichess has broadcast from top events, or only their newest months",
        "tcec" => "Download TCEC's engine games, or their latest season",
        "player lichess|chesscom <name> [--months n] [--speed s,…] [--rated]" => "Download a player's games into their own database, to prepare against them",
        "lichess [--rating n] [--month YYYY-MM]" => "Download a month of Lichess's rated games, keeping those of two players rated at least n (2400), no bullet or bots",
        "lichess months" => "List Lichess's months of rated games, and those each database of them holds",
        "games <id> [--player p] [--side white|black] [--opponent p] [--event e] [--from year] [--to year] [--min-elo n] [--result white|draw|black] [--eco code] [--position fen] [--sort newest|oldest|rating] [--offset n] [--limit n]" => "Search a database's games",
        "game <id> <game>" => "Print a game's PGN",
        "rename <id> <name>" => "Rename a database",
        "delete <id>" => "Delete a database",
    }
    Opening "opening" [] {
        "<fen|startpos|moves>" => "Name the opening a position or line reaches (ECO)",
    }
    Position "position" [] {
        "[--variant name] <fen|startpos|moves>" => "Print whose turn, check or mate, and the legal moves",
    }
    Notifications "notifications" [] {
        "" => "Print the notifications kept, newest first, as JSON",
        "read [id]" => "Mark one notification read, or all of them",
        "clear [id]" => "Remove one notification, or all of them",
    }
    Watch "watch" [] {
        "[channel|link]" => "Stream Lichess TV, a game or a broadcast as JSON lines",
    }
    Methods "methods" [] {
        "" => "List available CoreApi methods",
    }
    Version "version" ["--version", "-V"] {
        "" => "Print the CLI's version (also --version)",
    }
    Help "help" ["--help", "-h"] {
        "" => "Print this help",
    }
}

const DESCRIPTION_COLUMN: usize = 35;

fn help_line(call: &str, about: &str) -> String {
    if call.chars().count() < DESCRIPTION_COLUMN {
        format!("{call:DESCRIPTION_COLUMN$}{about}\n")
    } else {
        format!("{call}\n{:DESCRIPTION_COLUMN$}{about}\n", "")
    }
}

fn help() -> String {
    let mut out =
        String::from("KChess CLI\n\nUsage: kchess-cli [options] <command>\n\nCommands:\n");
    for spec in COMMANDS {
        for (usage, about) in spec.forms {
            let call = format!("  {} {usage}", spec.name);
            out.push_str(&help_line(call.trim_end(), about));
        }
    }
    out.push_str(
        "
Options:
  --data-dir <path>                Use another profile (default: the app's)
  --browser open|print             Open the login page or print its URL
  --no-credentials                 Disable OS credential storage
  --engine <path>                  Use a native Stockfish executable
  --embedded                       Run the core in this process, not the shared one

Interactive game commands: e4 or e2e4, undo, resign, new, status, pgn, quit.
Local games also accept draw and pause. Sessions are saved in the core library.
",
    );
    out
}

fn command(word: &str) -> Option<Command> {
    COMMANDS
        .iter()
        .find(|spec| spec.name == word || spec.aliases.contains(&word))
        .map(|spec| spec.command)
}

const MAX_INPUT_BYTES: u64 = 2_000_000;

#[cfg_attr(test, derive(Debug, PartialEq))]
struct Cli {
    options: Options,
    args: Vec<String>,
    engine: Option<String>,
}

fn parse(argv: &[String]) -> Result<Cli, String> {
    let mut options = Options {
        data_dir: crate::core::default_data_dir(),
        browser: Browser::Open,
        credentials: true,
        embedded: false,
    };
    let mut args = Vec::new();
    let mut engine = None;
    let mut values = argv.iter();
    let value_of = |flag: &str, next: Option<&String>| -> Result<String, String> {
        next.filter(|value| !value.starts_with("--"))
            .cloned()
            .ok_or_else(|| {
                format!(
                    "{flag} requires a {}.",
                    if flag == "--browser" { "mode" } else { "path" }
                )
            })
    };
    while let Some(value) = values.next() {
        match value.as_str() {
            "--" => {}
            "--engine" => engine = Some(value_of("--engine", values.next())?),
            "--data-dir" => {
                options.data_dir =
                    crate::core::absolute(&PathBuf::from(value_of("--data-dir", values.next())?));
            }
            "--browser" => {
                options.browser = match values.next().map(String::as_str) {
                    Some("open") => Browser::Open,
                    Some("print") => Browser::Print,
                    _ => return Err("--browser must be open or print.".into()),
                }
            }
            "--no-credentials" => options.credentials = false,
            "--embedded" => options.embedded = true,
            _ => args.push(value.clone()),
        }
    }
    Ok(Cli {
        options,
        args,
        engine,
    })
}

fn print(value: impl std::fmt::Display) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stdout().lock(), "{value}");
}

fn print_json(value: &impl serde::Serialize) {
    match serde_json::to_string(value) {
        Ok(line) => print(line),
        Err(cause) => eprintln!("[cli] The result could not be written as JSON: {cause}"),
    }
}

fn told_if_failed<T>(what: &str, result: Result<T, String>) -> Option<String> {
    let told = result
        .err()
        .map(|cause| format!("[cli] {what} failed: {cause}"));
    if let Some(told) = &told {
        eprintln!("{told}");
    }
    told
}

fn method_names() -> Vec<&'static str> {
    kchess_contracts::core_api::METHODS
        .iter()
        .map(|method| method.name)
        .collect()
}

#[expect(
    clippy::disallowed_types,
    reason = "`call` takes any method: its arguments and answer are JSON passed through"
)]
async fn arguments(args: &[String]) -> Result<Vec<serde_json::Value>, String> {
    let text = if args.first().map(String::as_str) == Some("--args-file") {
        let path = args.get(1).ok_or("--args-file requires a path.")?;
        small_file(path, "Arguments are too large.").await?
    } else {
        args.first().cloned().unwrap_or_else(|| "[]".into())
    };
    if text.len() as u64 > MAX_INPUT_BYTES {
        return Err("Arguments are too large.".into());
    }
    match serde_json::from_str(&text) {
        Ok(serde_json::Value::Array(values)) => Ok(values),
        Ok(_) => Err("Arguments must be a JSON array.".into()),
        Err(cause) => Err(format!("Arguments are not JSON: {cause}")),
    }
}

fn unknown_command(command: &str) -> String {
    let nearest = COMMANDS
        .iter()
        .map(|known| (levenshtein_distance(command, known.name), known.name))
        .min()
        .filter(|(distance, known)| *distance <= 2.min(known.len() / 2));
    match nearest {
        Some((_, known)) => format!("Unknown command: {command}. Did you mean {known}?"),
        None => format!("Unknown command: {command}. Run --help."),
    }
}

fn levenshtein_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(diagonal + usize::from(x != *y));
            diagonal = above;
        }
    }
    row[b.len()]
}

async fn run(argv: &[String]) -> Result<(), String> {
    let Cli {
        options,
        args,
        engine,
    } = parse(argv)?;
    let word = args.first().map_or("help", String::as_str);
    let command = command(word).ok_or_else(|| unknown_command(word))?;
    let rest = args.get(1..).unwrap_or_default();
    match command {
        Command::Help => print!("{}", help()),
        Command::Version => print(format_args!("kchess-cli {}", env!("CARGO_PKG_VERSION"))),
        Command::Methods => print_json(&method_names()),
        Command::Opening => print_json(&opening_name(rest)?),
        Command::Position => print_json(&position_info(rest)?),
        _ => return with_core(command, rest, &options, engine).await,
    }
    Ok(())
}

async fn with_core(
    command: Command,
    rest: &[String],
    options: &Options,
    engine: Option<String>,
) -> Result<(), String> {
    let (core, mut events) = CoreClient::open(options).await?;
    let result = async {
        if let Some(engine) = engine {
            core.request(calls::TrustEnginePath {
                path: engine.clone(),
            })
            .await?;
            core.request(calls::build(|| {
                Ok(calls::SaveEnginePath {
                    path: EnginePath::new(engine)?,
                })
            }))
            .await?;
        }
        match command {
            Command::Library => print_json(&core.request(calls::Library {}).await?),
            Command::Status => {
                let data = core.request(calls::LoadData {}).await?;
                let engine = core.request(calls::EngineStatus { variant: None }).await?;
                let online_game = core.request(calls::WatchOnlineGame {}).await?.value;
                print_json(&Status {
                    data,
                    engine,
                    online_game,
                });
            }
            Command::Login => {
                print_json(&core.request(calls::ConnectLichess {}).await?);
            }
            Command::Call => call_method(&core, rest).await?,
            Command::Analyze => analyze(&core, &mut events, rest).await?,
            Command::Play | Command::Local => {
                let computer = command == Command::Play;
                let (fen, words) = play::take_fen(rest)?;
                let (level, color, variant) = if computer {
                    play::choices(&words)?
                } else {
                    (None, None, play::local_variant(&words)?)
                };
                play::interactive(&core, &mut events, computer, level, color, variant, fen).await?;
            }
            Command::Puzzle => {
                let id = rest.first().map(String::as_str);
                puzzle::interactive(&core, &mut events, id).await?;
            }
            Command::Pgn => {
                let link = rest.first().map(String::as_str).unwrap_or_default();
                print(linked_pgn(&core, link).await?.trim_end());
            }
            Command::Review => {
                let pgn = review_input(&core, rest).await?;
                print_json(&review::run(&core, &mut events, &pgn).await?);
            }
            Command::Watch => watch(&core, &mut events, rest).await?,
            Command::Notifications => {
                let entries = match notifications_change(rest)? {
                    None => core.request(calls::Notifications {}).await?,
                    Some((Change::Read, id)) => {
                        core.request(calls::MarkNotificationsRead { id }).await?
                    }
                    Some((Change::Clear, id)) => {
                        core.request(calls::ClearNotifications { id }).await?
                    }
                };
                print_json(&entries);
            }
            Command::Db => db::run(&core, &mut events, db::parse(rest)?).await?,
            Command::Explore => {
                let (kind, fen, options) = explore_request(rest)?;
                core.request(calls::ResumeOnline {}).await?;
                let lookup = core
                    .request(calls::build(|| {
                        Ok(calls::PositionLookup {
                            kind,
                            fen: Fen::new(fen)?,
                            options: Some(LookupOptions::new(options)?),
                        })
                    }))
                    .await?;
                print_json(&lookup);
            }
            Command::Help
            | Command::Version
            | Command::Methods
            | Command::Opening
            | Command::Position => {}
        }
        Ok(())
    }
    .await;
    core.close().await;
    result
}

async fn call_method(core: &CoreClient, rest: &[String]) -> Result<(), String> {
    let method = rest.first().map(String::as_str).unwrap_or_default();
    if !method_names().contains(&method) {
        return Err("Unknown CoreApi method. Run methods to list them.".into());
    }
    let parameters = arguments(rest.get(1..).unwrap_or_default()).await?;
    let assists =
        kchess_contracts::core_api::method(method).is_some_and(|method| method.assist.is_some());
    if assists {
        core.request(calls::ResumeOnline {}).await?;
    }
    print(&core.call_by_name(method, parameters).await?);
    Ok(())
}

async fn analyze(
    core: &CoreClient,
    events: &mut crate::core::Events,
    rest: &[String],
) -> Result<(), String> {
    let request = analysis_request("analyze", rest)?;
    core.request(calls::ResumeOnline {}).await?;
    core.request(calls::StartAnalysis { request }).await?;
    let mut wait = Wait::new(events);
    let failed = loop {
        match wait.next().await {
            Next::Event(CoreEvent::Analysis(update)) => {
                let done = update.done;
                let failed =
                    (update.reason == Some(AnalysisReason::Failed)).then(|| update.error.clone());
                print_json(&update);
                if done {
                    break failed;
                }
            }
            Next::Event(_) | Next::Line(_) | Next::Tick => {}
            Next::Interrupted | Next::Closed | Next::InputEnded => break None,
        }
    };
    told_if_failed(
        "Stopping the analysis",
        core.request(calls::StopAnalysis {
            kill: None,
            client: None,
        })
        .await,
    );
    match failed {
        Some(error) => {
            Err(error.map_or_else(|| "The analysis failed.".into(), |said| said.english()))
        }
        None => Ok(()),
    }
}

async fn watch(
    core: &CoreClient,
    events: &mut crate::core::Events,
    rest: &[String],
) -> Result<(), String> {
    let target = watch_target(rest)?;
    core.request(calls::ResumeOnline {}).await?;
    let session = match target {
        Watched::Feed(target) => {
            core.request(WatchTarget::new(target).map(|target| calls::Watch { target }))
                .await?
        }
        Watched::Round(round) => {
            core.request(LichessId::new(round).map(|round_id| calls::WatchBroadcast { round_id }))
                .await?
        }
        Watched::Tour(id) => {
            let tour = core
                .request(LichessId::new(id).map(|id| calls::BroadcastTour { id }))
                .await?;
            let round = kchess_games::broadcast::opening_round(&tour)
                .ok_or("That broadcast has no rounds yet.")?;
            core.request(
                LichessId::new(round.id.clone()).map(|round_id| calls::WatchBroadcast { round_id }),
            )
            .await?
        }
    };
    let watched = watch_frames(events, session).await;
    told_if_failed(
        "Stopping watching",
        core.request(calls::StopWatching { session: None }).await,
    );
    watched
}

async fn linked_pgn(core: &CoreClient, link: &str) -> Result<String, String> {
    use kchess_domain::links::{game_link, study_link};
    if let Some(game) = game_link(link) {
        Ok(core
            .request(calls::build(|| {
                Ok(calls::ExportGame {
                    id: GameId::new(game.id)?,
                })
            }))
            .await?)
    } else if let Some((study, chapter)) = study_link(link) {
        let chapter = core
            .request(calls::build(|| {
                Ok(calls::LichessStudyChapter {
                    id: LichessId::new(study)?,
                    chapter: StudyId::new(chapter)?,
                })
            }))
            .await?;
        Ok(chapter.pgn)
    } else {
        Err("pgn takes a lichess.org game or study link.".into())
    }
}

#[derive(Debug, PartialEq)]
enum Change {
    Read,
    Clear,
}

fn notifications_change(
    words: &[String],
) -> Result<Option<(Change, Option<NotificationId>)>, String> {
    let change = match words.first().map(String::as_str) {
        None => return Ok(None),
        Some("read") => Change::Read,
        Some("clear") => Change::Clear,
        Some(_) => {
            return Err("notifications takes read or clear, and a notification's id.".into());
        }
    };
    match words.get(1..).unwrap_or_default() {
        [] => Ok(Some((change, None))),
        [id] => NotificationId::new(id.clone())
            .map(|id| Some((change, Some(id))))
            .map_err(|refused| refused.to_string()),
        _ => Err("notifications takes one notification's id at most.".into()),
    }
}

#[derive(Debug, PartialEq)]
enum Watched {
    Feed(WatchTargetFields),
    Round(String),
    Tour(String),
}

fn watch_target(words: &[String]) -> Result<Watched, String> {
    use kchess_domain::links::{BroadcastLink, broadcast_link, game_link};
    use kchess_domain::misc::constants::TV_CHANNELS;
    let word = words.first().map_or("best", String::as_str);
    if let Some((channel, _)) = TV_CHANNELS
        .iter()
        .find(|(channel, _)| channel.eq_ignore_ascii_case(word))
    {
        return Ok(Watched::Feed(WatchTargetFields::Channel(
            (*channel).to_owned(),
        )));
    }
    match broadcast_link(word) {
        Some(BroadcastLink::Tour(tour)) => return Ok(Watched::Tour(tour)),
        Some(BroadcastLink::Round { round, .. }) => return Ok(Watched::Round(round)),
        None => {}
    }
    let link = if word.contains('/') {
        word.to_string()
    } else {
        format!("https://lichess.org/{word}")
    };
    game_link(&link)
        .map(|game| Watched::Feed(WatchTargetFields::Game(game.id)))
        .ok_or_else(|| {
            format!(
                "watch takes a TV channel ({}), or a Lichess game or broadcast link.",
                TV_CHANNELS.map(|(channel, _)| channel).join(", ")
            )
        })
}

async fn watch_frames(events: &mut crate::core::Events, session: u64) -> Result<(), String> {
    let mut wait = Wait::new(events);
    loop {
        match wait.next().await {
            Next::Interrupted | Next::InputEnded => return Ok(()),
            Next::Closed => return Err("The core closed.".into()),
            Next::Event(CoreEvent::WatchFrame(frame)) => print_json(&frame),
            Next::Event(CoreEvent::WatchBroadcast(update)) => {
                if let Some(error) = update.error {
                    return Err(error.english());
                }
                print_json(&update);
                if update.ended == Some(true) {
                    return Ok(());
                }
            }
            Next::Event(CoreEvent::WatchState(state)) if state.phase == WatchPhase::Error => {
                return Err(state
                    .message
                    .map_or_else(|| "Watching failed.".into(), |said| said.english()));
            }
            Next::Event(CoreEvent::WatchState(state))
                if state.session == session && state.phase == WatchPhase::Ended =>
            {
                return match state.message {
                    Some(message) => Err(message.english()),
                    None => Ok(()),
                };
            }
            Next::Event(_) | Next::Line(_) | Next::Tick => {}
        }
    }
}

async fn review_input(core: &CoreClient, words: &[String]) -> Result<String, String> {
    let text = words.join(" ");
    let text = text.trim();
    if text.is_empty() {
        return Err("review requires a game: a Lichess link, a PGN file or moves.".into());
    }
    if kchess_domain::links::game_link(text).is_some()
        || kchess_domain::links::study_link(text).is_some()
    {
        return linked_pgn(core, text).await;
    }
    let path = std::path::Path::new(text);
    if path.is_file() {
        return small_file(text, &format!("{text} is too large.")).await;
    }
    Ok(text.to_string())
}

async fn small_file(path: &str, too_large: &str) -> Result<String, String> {
    let size = tokio::fs::metadata(path)
        .await
        .map_err(|cause| format!("Cannot read {path}: {cause}"))?
        .len();
    if size > MAX_INPUT_BYTES {
        return Err(too_large.into());
    }
    tokio::fs::read_to_string(path)
        .await
        .map_err(|cause| format!("Cannot read {path}: {cause}"))
}

fn analysis_request(command: &str, words: &[String]) -> Result<AnalysisRequest, String> {
    let request = analysis_fields(command, words)?;
    AnalysisRequest::new(request).map_err(|refused| refused.message)
}

fn analysis_fields(command: &str, words: &[String]) -> Result<AnalysisRequestFields, String> {
    let (variant, words) = match words {
        [flag, name, rest @ ..] if flag == "--variant" => {
            (play::local_variant(std::slice::from_ref(name))?, rest)
        }
        [flag] if flag == "--variant" => return Err("--variant needs a variant.".into()),
        words => (None, words),
    };
    let text = words.join(" ");
    let header = kchess_domain::pgn::parse_pgn(&text)
        .first()
        .and_then(|game| game.header("Variant").map(str::to_string));
    let variant = match (variant, header) {
        (Some(variant), _) => Some(variant),
        (None, Some(name)) => Some(review::pgn_variant(&name)?),
        (None, None) => None,
    };
    match variant {
        Some(variant) if !variant.standard_rules() => {
            variant_analysis_request(command, variant, &text)
        }
        _ => standard_analysis_request(command, words),
    }
}

fn variant_analysis_request(
    command: &str,
    variant: Variant,
    text: &str,
) -> Result<AnalysisRequestFields, String> {
    use kchess_domain::rules;
    let text = text.trim();
    let fen = match text {
        "" => return Err(format!("{command} requires a FEN or moves.")),
        "startpos" => Some(variant.default_fen()),
        text => rules::setup_start(variant, text).map(|position| rules::make_fen(&position)),
    };
    let request = |fen: String| AnalysisRequestFields {
        variant: Some(variant),
        ..three_lines(fen)
    };
    if let Some(fen) = fen {
        return Ok(request(fen));
    }
    let variant = variant.as_str();
    let pgn = if text.starts_with('[') {
        text.to_string()
    } else {
        format!("[Variant \"{variant}\"]\n\n{text}")
    };
    let tree = kchess_domain::tree::tree_from_pgn(&pgn)
        .ok_or_else(|| format!("Not a legal {variant} position or moves: {text}"))?;
    let mut moves = Vec::new();
    let mut node = &tree;
    while let Some(next) = node.children.first() {
        moves.push(next.uci.clone());
        node = next;
    }
    Ok(AnalysisRequestFields {
        root_fen: Some(tree.fen.clone()),
        moves: Some(moves),
        ..request(node.fen.clone())
    })
}

fn standard_analysis_request(
    command: &str,
    words: &[String],
) -> Result<AnalysisRequestFields, String> {
    if let Ok(fen) = analysis_fen(words) {
        return Ok(three_lines(fen));
    }
    let text = words.join(" ");
    let line = review::main_line(&text).map_err(|cause| match text.trim() {
        "" => format!("{command} requires a FEN or moves."),
        _ if cause.starts_with("Move ") => cause,
        text => format!("Not a legal position or moves: {text}"),
    })?;
    let fen = kchess_domain::replay::replay_positions(&line.fen, &line.moves)
        .pop()
        .map(|position| position.fen)
        .ok_or("Not a legal position.")?;
    Ok(AnalysisRequestFields {
        root_fen: Some(line.fen),
        moves: Some(line.moves),
        ..three_lines(fen)
    })
}

fn three_lines(fen: String) -> AnalysisRequestFields {
    AnalysisRequestFields {
        fen,
        lines: 3,
        infinite: None,
        root_fen: None,
        moves: None,
        client_id: None,
        variant: None,
        lichess_engine: None,
        beside: None,
    }
}

fn analysis_fen(words: &[String]) -> Result<String, String> {
    let fen = words.join(" ");
    let fen = match fen.trim() {
        "" => return Err("analyze requires a FEN.".into()),
        "startpos" => kchess_domain::rules::INITIAL_FEN.to_string(),
        fen => fen.to_string(),
    };
    if kchess_domain::position::fen_problem(&fen).is_some() {
        return Err(format!("Not a legal position: {fen}"));
    }
    Ok(fen)
}

fn opening_name(words: &[String]) -> Result<OpeningOutput, String> {
    let request = analysis_fields("opening", words)?;
    if request.variant.is_some() {
        return Err("Opening names are for standard chess only.".into());
    }
    let root = request.root_fen.as_deref().unwrap_or(&request.fen);
    let moves = request.moves.as_deref().unwrap_or_default();
    let ply = moves.len() as f64;
    let named = kchess_domain::training::openings::opening_at("standard", root, moves, ply)
        .ok_or("No named opening there.")?;
    Ok(OpeningOutput {
        eco: named.eco,
        name: named.name,
        fen: request.fen,
    })
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Status {
    data: kchess_contracts::types::AppData,
    engine: kchess_contracts::types::EngineStatus,
    online_game: kchess_contracts::types::GameFacts,
}

#[derive(serde::Serialize, Debug, PartialEq)]
struct OpeningOutput {
    eco: String,
    name: String,
    fen: String,
}

#[derive(serde::Serialize, Debug, PartialEq)]
struct PositionOutput {
    fen: Option<String>,
    turn: Option<&'static str>,
    check: Option<bool>,
    checkmate: Option<bool>,
    stalemate: Option<bool>,
    insufficient: Option<bool>,
    legal: Vec<String>,
}

fn position_info(words: &[String]) -> Result<PositionOutput, String> {
    let request = analysis_fields("position", words)?;
    let variant = request.variant.unwrap_or_default();
    let position = kchess_domain::rules::setup_start(variant, &request.fen);
    let info = position.as_ref().map(kchess_domain::position::info);
    let legal = position
        .as_ref()
        .map(kchess_domain::position::legal_sans)
        .unwrap_or_default();
    Ok(PositionOutput {
        fen: info.as_ref().map(|info| info.fen.clone()),
        turn: info.as_ref().map(|info| info.turn),
        check: info.as_ref().map(|info| info.check),
        checkmate: info.as_ref().map(|info| info.checkmate),
        stalemate: info.as_ref().map(|info| info.stalemate),
        insufficient: info.as_ref().map(|info| info.insufficient),
        legal,
    })
}

fn explore_request(
    words: &[String],
) -> Result<(PositionLookupKind, String, LookupOptionsFields), String> {
    let named = words
        .first()
        .and_then(|word| PositionLookupKind::from_key(word))
        .filter(|kind| *kind != PositionLookupKind::Player);
    let words = if named.is_some() { &words[1..] } else { words };
    let (database, words) = match (named, words) {
        (Some(PositionLookupKind::Database), [id, rest @ ..]) => (Some(id.clone()), rest),
        (Some(PositionLookupKind::Database), []) => {
            return Err("explore database requires a database's id.".into());
        }
        _ => (None, words),
    };
    let request = analysis_fields("explore", words)?;
    if database.is_some() {
        if request.variant.is_some() {
            return Err("Game databases are standard chess only.".into());
        }
        let options = LookupOptionsFields {
            database,
            ..LookupOptionsFields::default()
        };
        return Ok((PositionLookupKind::Database, request.fen, options));
    }
    let fen = request.fen;
    if let Some(variant) = request.variant {
        return match named {
            None | Some(PositionLookupKind::Opening) => {
                let options = LookupOptionsFields {
                    variant: Some(variant),
                    ..LookupOptionsFields::default()
                };
                Ok((PositionLookupKind::Opening, fen, options))
            }
            Some(PositionLookupKind::Tablebase)
                if matches!(variant, Variant::Atomic | Variant::Antichess) =>
            {
                let options = LookupOptionsFields {
                    variant: Some(variant),
                    ..LookupOptionsFields::default()
                };
                Ok((PositionLookupKind::Tablebase, fen, options))
            }
            Some(PositionLookupKind::Tablebase) => {
                Err("Lichess's tablebases cover standard chess, Atomic and Antichess.".into())
            }
            Some(_) => Err("Masters games are standard chess only.".into()),
        };
    }
    let kind = named.unwrap_or_else(|| {
        use kchess_domain::position::{LICHESS_TABLEBASE_PIECES, tablebase_covers};
        let covered = kchess_domain::rules::standard_from_fen(&fen)
            .is_some_and(|pos| tablebase_covers(&pos, LICHESS_TABLEBASE_PIECES));
        if covered {
            PositionLookupKind::Tablebase
        } else {
            PositionLookupKind::Masters
        }
    });
    Ok((kind, fen, LookupOptionsFields::default()))
}

fn main() -> ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let cli = std::thread::Builder::new()
        .name("kchess-cli".into())
        .stack_size(kchess_service::CORE_STACK)
        .spawn(move || {
            let runtime = kchess_service::core_runtime()
                .map_err(|cause| format!("Could not start: {cause}"))?;
            runtime.block_on(run(&argv))
        });
    let result = match cli.map(std::thread::JoinHandle::join) {
        Ok(Ok(result)) => result,
        Ok(Err(panic)) => std::panic::resume_unwind(panic),
        Err(cause) => Err(format!("Could not start: {cause}")),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(cause) => {
            eprintln!("[cli] Command failed: {cause}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_position_names_its_turn_mate_and_legal_moves() {
        let words = |text: &str| text.split(' ').map(str::to_string).collect::<Vec<_>>();
        let start = super::position_info(&words("startpos")).expect("the start");
        assert_eq!(start.turn, Some("white"));
        assert_eq!(start.legal.len(), 20);
        let mated = super::position_info(&words("1. f3 e5 2. g4 Qh4#")).expect("the mate");
        assert_eq!(mated.checkmate, Some(true));
        assert_eq!(mated.turn, Some("white"));
        assert!(mated.legal.is_empty());
        assert!(
            super::position_info(&words("1. e4 e4")).is_err_and(|cause| cause.starts_with("Move "))
        );
        let zh = super::position_info(&words("--variant crazyhouse 1. e4 d5 2. exd5 Qxd5"))
            .expect("a Crazyhouse position");
        assert!(zh.legal.iter().any(|san| san == "P@e3"), "{zh:?}");
        let hill = super::position_info(&words(
            "--variant kingOfTheHill 1. d4 e5 2. Kd2 Ke7 3. Kd3 Ke6 4. Ke4",
        ))
        .expect("a King of the Hill position");
        assert!(hill.legal.is_empty(), "{hill:?}");
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn an_unquoted_position_keeps_its_counts_of_checks() {
        const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -";
        let taken = |line: String| {
            let words: Vec<String> = line.split(' ').map(str::to_string).collect();
            play::take_fen(&words).unwrap()
        };
        for counts in ["0 1", "3+3 0 1", "0 1 +0+0"] {
            let fen = format!("{START} {counts}");
            assert_eq!(
                taken(format!("threeCheck --fen {fen} white")),
                (Some(fen), strings(&["threeCheck", "white"]))
            );
        }
        assert_eq!(
            taken(format!("--fen {START} club 3")),
            (Some(START.to_string()), strings(&["club", "3"]))
        );
    }

    #[test]
    fn analyze_reads_a_variant_by_its_own_rules() {
        let request = analysis_fields(
            "analyze",
            &strings(&[
                "--variant",
                "crazyhouse",
                "1.",
                "e4",
                "d5",
                "2.",
                "exd5",
                "Qxd5",
                "3.",
                "P@e3",
            ]),
        )
        .unwrap();
        assert_eq!(request.variant, Some(Variant::Crazyhouse));
        assert_eq!(
            request.moves.unwrap(),
            ["e2e4", "d7d5", "e4d5", "d8d5", "P@e3"]
        );
        assert!(request.fen.contains("[p]"), "{}", request.fen);
        assert_eq!(
            request.root_fen.as_deref(),
            Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR[] w KQkq - 0 1")
        );
        let request = analysis_fields(
            "analyze",
            &strings(&["[Variant \"Atomic\"]", "1.", "e4", "d5", "2.", "exd5"]),
        )
        .unwrap();
        assert_eq!(request.variant, Some(Variant::Atomic));
        assert_eq!(
            request.fen,
            "rnbqkbnr/ppp1pppp/8/8/8/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2"
        );
        let start =
            analysis_fields("analyze", &strings(&["--variant", "horde", "startpos"])).unwrap();
        assert_eq!(start.variant, Some(Variant::Horde));
        assert!(start.fen.contains("PPPPPPPP/PPPPPPPP"));
        assert!(
            analysis_fields("analyze", &strings(&["--variant", "bughouse", "startpos"])).is_err()
        );
        let request =
            analysis_fields("analyze", &strings(&["--variant", "chess960", "e4"])).unwrap();
        assert_eq!(request.variant, None);
    }

    #[test]
    fn analyze_reads_moves_and_keeps_their_history() {
        let request =
            analysis_fields("analyze", &strings(&["1.", "e4", "e5", "2.", "Nf3"])).unwrap();
        assert_eq!(
            request.fen,
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2"
        );
        assert_eq!(request.moves.unwrap(), ["e2e4", "e7e5", "g1f3"]);
        assert_eq!(
            request.root_fen.as_deref(),
            Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
        );
        assert_eq!(
            analysis_fields("analyze", &strings(&["e4", "Ke7"])).unwrap_err(),
            "Move 1 (Ke7) is not legal there."
        );
        assert_eq!(
            analysis_fields("analyze", &[]).unwrap_err(),
            "analyze requires a FEN or moves."
        );
        let start = analysis_fields("analyze", &strings(&["startpos"])).unwrap();
        assert_eq!(start.moves, None);
    }
}
