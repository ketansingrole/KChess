use kchess_contracts::calls::{self, CoreCall};
use kchess_contracts::check::{ArchivedGame, LibraryId, SessionBase};
use kchess_contracts::types::{
    ComputerSession, EngineLevel, HistoryKind, PlayedGame, SessionDocument, SessionKind,
};
use std::time::{Duration, Instant};

use crate::core::Events;
use kchess_domain::color::ColorChoice;
use kchess_domain::games::Outcome;
use kchess_domain::games::archive::Snapshot;
use kchess_domain::games::computer::{self, ComputerGame, Opponent};
use kchess_domain::games::local::{self, LocalGame};
use kchess_domain::games::{Host, Setup};
use kchess_domain::result::GameResult;
use kchess_domain::variant::Variant;
use kchess_games::computer::{
    Answer, Asked, ComputerContext, ComputerController, ComputerEffect, ComputerInput,
    ComputerRefusal, NewGame, Search,
};
use kchess_games::controller::{Controller as _, SessionId, Verdict};
use kchess_games::history::{self, HistoryPlace, Write};

use crate::core::CoreClient;
use crate::wait::{Next, Wait};

enum Game {
    Computer(ComputerController),
    Local(LocalGame),
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum Ended<'a> {
    Computer(kchess_domain::games::computer::Verdict),
    Local(&'a kchess_domain::records::games::GameEnd),
}

#[derive(serde::Serialize)]
struct Shown<'a> {
    fen: String,
    moves: &'a [String],
    result: Option<Ended<'a>>,
}

#[derive(serde::Serialize)]
struct ShownPgn {
    pgn: String,
}

struct Session<'a> {
    core: &'a CoreClient,
    game: Game,
    search: Option<Search>,
    history: HistoryPlace,
    games: Vec<PlayedGame>,
    started: Instant,
    failed: bool,
    based_on: Option<(SessionKind, Option<SessionDocument>)>,
}

impl Session<'_> {
    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    fn context(&self) -> Result<ComputerContext, String> {
        Ok(ComputerContext {
            host: Host {
                now: self.now(),
                allowed: true,
                ready: true,
            },
            open: true,
            roll: kchess_games::random_unit()?,
        })
    }

    fn computer(&self) -> Option<&ComputerGame> {
        match &self.game {
            Game::Computer(controller) => Some(controller.game()),
            Game::Local(_) => None,
        }
    }

    fn opponent_name(&self) -> String {
        self.computer()
            .and_then(|game| game.opponent().name())
            .unwrap_or_else(|| "Stockfish".into())
    }

    fn setup(&self) -> &Setup {
        match &self.game {
            Game::Computer(controller) => controller.game().setup(),
            Game::Local(game) => &game.state().setup,
        }
    }

    fn moves(&self) -> &[String] {
        match &self.game {
            Game::Computer(controller) => controller.game().moves(),
            Game::Local(game) => game.moves(),
        }
    }

    fn result(&self) -> Option<Ended<'_>> {
        match &self.game {
            Game::Computer(controller) => controller.game().result().map(Ended::Computer),
            Game::Local(game) => game.result().map(Ended::Local),
        }
    }

    fn over(&self) -> bool {
        match &self.game {
            Game::Computer(controller) => controller.game().over(),
            Game::Local(game) => game.over(),
        }
    }

    fn fen(&self) -> String {
        let setup = self.setup();
        kchess_domain::replay::replay_setup(setup.variant, &setup.fen, self.moves())
            .map(|replay| replay.fen)
            .unwrap_or_else(|| setup.fen.clone())
    }

    fn typed_uci(&self, text: &str) -> String {
        kchess_domain::rules::setup_start(self.setup().variant, &self.fen())
            .and_then(|position| kchess_domain::position::typed_uci(&position, text))
            .unwrap_or_else(|| text.to_string())
    }

    fn outcome(&self) -> Option<Outcome> {
        match &self.game {
            Game::Computer(controller) => controller.game().outcome(),
            Game::Local(game) => game.outcome(),
        }
    }

    fn pgn(&self) -> Result<String, kchess_domain::refusal::Refusal> {
        let result = GameResult::from(self.outcome()).as_str();
        let opponent = self.opponent_name();
        let (white, black, event) = match &self.game {
            Game::Local(_) => ("White", "Black", local::EVENT),
            Game::Computer(controller) => {
                let (white, black) = computer::players(controller.game().color(), &opponent);
                (white, black, computer::EVENT)
            }
        };
        let setup = self.setup();
        let headers = [
            ("Black", black),
            ("Event", event),
            ("Result", result),
            ("White", white),
        ];
        kchess_domain::pgn::setup_pgn(setup.variant, &setup.fen, self.moves(), &headers)
    }

    fn show(&self) {
        crate::print_json(&Shown {
            fen: self.fen(),
            moves: self.moves(),
            result: self.result(),
        });
    }

    async fn save<C: CoreCall>(&mut self, call: C) -> bool {
        if let Err(cause) = self.core.request(call).await {
            eprintln!("[cli] Saving failed: {cause}");
            self.failed = true;
            return false;
        }
        true
    }

    async fn save_session(&mut self, kind: SessionKind, session: SessionDocument) {
        let based_on = match &self.based_on {
            Some((read, base)) if *read == kind => Some(SessionBase::of(base.as_ref())),
            _ => None,
        };
        let tracked = based_on.is_some();
        let saved = self
            .save(calls::SaveSession {
                kind,
                session: session.clone(),
                based_on,
            })
            .await;
        if saved && tracked {
            self.based_on = Some((kind, Some(session)));
        }
    }

    async fn written(&mut self, writes: Vec<Write>) {
        history::apply_to(&mut self.games, &writes);
        for write in writes {
            match write {
                Write::SaveGame(game) => {
                    self.save(calls::SaveArchivedGame {
                        game: ArchivedGame::of(&game),
                    })
                    .await;
                }
                Write::RemoveGame(id) => {
                    self.save(calls::build(|| {
                        Ok(calls::RemoveArchivedGame {
                            id: LibraryId::new(id)?,
                        })
                    }))
                    .await;
                }
                Write::SaveSession { kind, identity } => {
                    self.save_session(kind, SessionDocument::Archive(identity))
                        .await
                }
            }
        }
    }

    fn archive_host(&self) -> (Snapshot, bool) {
        let source = match &self.game {
            Game::Computer(controller) => controller.game().archive_snapshot(),
            Game::Local(game) => game.archive_snapshot(),
        };
        let has_play = !self.moves().is_empty() || self.result().is_some();
        (source, has_play)
    }

    async fn persist(&mut self) {
        let (kind, session) = match &self.game {
            Game::Computer(controller) => (
                SessionKind::Computer,
                SessionDocument::Computer(controller.game().session(self.now())),
            ),
            Game::Local(game) => (
                SessionKind::Local,
                SessionDocument::Local(game.session(self.now())),
            ),
        };
        self.save_session(kind, session).await;
        let (source, has_play) = self.archive_host();
        let finished = self.over();
        let writes = self
            .history
            .save(finished, Some(source), has_play, &self.games);
        self.written(writes).await;
    }

    async fn choose_color(&mut self, color: ColorChoice) -> Result<(), String> {
        let color = kchess_games::draw_color(color)?;
        let Some(game) = self.computer() else {
            return Ok(());
        };
        if game.color() == color && !self.over() {
            return Ok(());
        }
        if !self.moves().is_empty() && !self.over() {
            return Err(
                "A game is in progress: finish it, or type new, before choosing a colour.".into(),
            );
        }
        self.reset_history().await;
        self.act(ComputerInput::Restart { color }).await?;
        self.persist().await;
        Ok(())
    }

    async fn choose_stockfish(&mut self) -> Result<(), String> {
        let Some(game) = self.computer() else {
            return Ok(());
        };
        if game.opponent().people().is_none() {
            return Ok(());
        }
        let chosen = NewGame {
            opponent: Opponent::Engine,
            ..NewGame::like(game)
        };
        if !self.moves().is_empty() && !self.over() {
            return Err(format!(
                "A game is in progress against {}: finish it, or type new, before choosing \
                 Stockfish's level.",
                self.opponent_name()
            ));
        }
        self.reset_history().await;
        self.act(ComputerInput::Start(Box::new(chosen))).await?;
        self.persist().await;
        Ok(())
    }

    async fn choose_setup(&mut self, variant: Variant, fen: Option<&str>) -> Result<(), String> {
        let now = self.now();
        if fen.is_none() && self.setup().variant == variant && !self.over() {
            return Ok(());
        }
        if !self.moves().is_empty() && !self.over() {
            return Err(
                "A game is in progress: finish it, or type new, before choosing a variant.".into(),
            );
        }
        let fen = if let Some(fen) = fen {
            playable_fen(variant, fen)?
        } else if variant == Variant::Chess960 {
            kchess_domain::rules::chess960_fen(kchess_games::random_chess960()?)
        } else {
            variant.default_fen()
        };
        self.reset_history().await;
        let setup = Setup { variant, fen };
        match &mut self.game {
            Game::Local(game) => {
                let clock = game.clock();
                game.start(setup, clock, now).map_err(|e| e.message())?;
            }
            Game::Computer(controller) => {
                let game = NewGame::like(controller.game());
                let opponent = if setup.is_standard_start() {
                    game.opponent
                } else {
                    Opponent::Engine
                };
                let chosen = NewGame {
                    setup,
                    opponent,
                    ..game
                };
                self.act(ComputerInput::Start(Box::new(chosen))).await?;
            }
        }
        self.persist().await;
        Ok(())
    }

    async fn reset_history(&mut self) {
        let (source, has_play) = self.archive_host();
        let writes = self.history.reset(Some(source), has_play, &self.games);
        self.written(writes).await;
    }

    async fn act(&mut self, input: ComputerInput) -> Result<bool, String> {
        let context = self.context()?;
        let Game::Computer(controller) = &mut self.game else {
            return Ok(false);
        };
        let outcome = controller.step(input, &context);
        if let Verdict::Refused(ComputerRefusal::Setup(cause)) = &outcome.verdict {
            return Err(cause.message());
        }
        let applied = outcome.applied();
        for issued in outcome.effects {
            match issued.effect {
                ComputerEffect::Search(search) => self.search = Some(*search),
                ComputerEffect::StopEngine => {
                    crate::told_if_failed(
                        "Stopping the engine",
                        self.core.request(calls::StopEngine {}).await,
                    );
                }
                ComputerEffect::Moved { san, computer } => {
                    if computer {
                        crate::print(format_args!("{}: {san}", self.opponent_name()));
                    }
                    self.persist().await;
                }
                ComputerEffect::LowTime => self.persist().await,
                ComputerEffect::CheckEngine => {
                    eprintln!("Engine: the last engine operation failed.");
                }
            }
        }
        Ok(applied)
    }

    fn next_search(&mut self) -> Option<(Search, Result<Asked, String>)> {
        let search = self.search.take()?;
        let Game::Computer(controller) = &self.game else {
            return None;
        };
        if !controller.waits_for(&search) {
            return None;
        }
        let asked = search
            .asked(controller.game())
            .map_err(|cause| cause.message);
        Some((search, asked))
    }

    async fn answer(&self, search: &Search, asked: Result<Asked, String>) -> Answer {
        let found = match asked {
            Ok(Asked::Lookup(call)) => {
                let found = self.core.request(call).await;
                if let Err(cause) = &found {
                    eprintln!("Openings: {cause}");
                }
                return search.found(found.ok());
            }
            Ok(Asked::Human(call)) => self.core.request(call).await,
            Ok(Asked::Engine(call)) => self.core.request(call).await,
            Err(cause) => Err(cause),
        };
        match found {
            Ok(uci) => Answer::Move(uci),
            Err(cause) => {
                eprintln!("Engine: {cause}");
                Answer::Failed
            }
        }
    }

    async fn computer_turn(&mut self) -> Result<(), String> {
        if self.search.is_none() {
            self.act(ComputerInput::TryAgain).await?;
        }
        while let Some((search, asked)) = self.next_search() {
            let answer = self.answer(&search, asked).await;
            let search = Box::new(search);
            self.act(ComputerInput::Answered { search, answer }).await?;
        }
        Ok(())
    }

    async fn command(&mut self, command: &str) -> Result<bool, String> {
        let typed = self.typed_uci(command);
        let now = self.now();
        match &mut self.game {
            Game::Computer(controller) => {
                let color = controller.game().color();
                match command {
                    "undo" => self.act(ComputerInput::Takeback).await?,
                    "resign" => self.act(ComputerInput::Resign).await?,
                    "new" => {
                        self.reset_history().await;
                        self.act(ComputerInput::Restart { color }).await?
                    }
                    _ => return self.act(ComputerInput::Move(typed)).await,
                };
            }
            Game::Local(game) => match command {
                "undo" => game.takeback(now),
                "resign" => {
                    let fen = self.fen();
                    let turn = kchess_domain::rules::fen_turn(&fen);
                    let Game::Local(game) = &mut self.game else {
                        return Ok(false);
                    };
                    game.resign(turn);
                }
                "draw" => game.agree_draw(),
                "pause" => {
                    game.toggle_pause(now);
                }
                "new" => {
                    self.reset_history().await;
                    let Game::Local(game) = &mut self.game else {
                        return Ok(false);
                    };
                    let (setup, clock) = (game.state().setup.clone(), game.clock());
                    game.start(setup, clock, now).map_err(|e| e.message())?;
                }
                _ => {
                    let (san, _) = game.play(&typed, now);
                    if san.is_none() {
                        return Ok(false);
                    }
                }
            },
        }
        Ok(true)
    }

    async fn expire(&mut self) -> bool {
        let now = self.now();
        match &mut self.game {
            Game::Computer(_) => {
                let ticked = self.act(ComputerInput::Tick).await;
                let fell = matches!(ticked, Ok(true));
                crate::told_if_failed("Reading the clock", ticked);
                fell
            }
            Game::Local(game) => game.expire(now),
        }
    }
}

pub type Choices = (Option<EngineLevel>, Option<ColorChoice>, Option<Variant>);

fn variant_named(word: &str) -> Option<Variant> {
    Variant::ALL
        .iter()
        .copied()
        .find(|variant| variant.as_str().eq_ignore_ascii_case(word))
}

pub fn choices(words: &[String]) -> Result<Choices, String> {
    let (mut level, mut color, mut variant) = (None, None, None);
    for word in words {
        match (ColorChoice::from_key(word), variant_named(word)) {
            (Some(chosen), _) if color.is_none() => color = Some(chosen),
            (_, Some(named)) if variant.is_none() => variant = Some(named),
            (_, Some(_)) => return Err(format!("Unexpected argument {word}.")),
            _ if level.is_none() => {
                level = Some(
                    EngineLevel::from_key(word).ok_or_else(|| format!("Unknown level {word}."))?,
                );
            }
            _ => return Err(format!("Unexpected argument {word}.")),
        }
    }
    Ok((level, color, variant))
}

pub fn take_fen(words: &[String]) -> Result<(Option<String>, Vec<String>), String> {
    let Some(at) = words.iter().position(|word| word == "--fen") else {
        return Ok((None, words.to_vec()));
    };
    let field = |index: usize, word: &str| match index {
        1 => matches!(word, "w" | "b"),
        2 => word
            .chars()
            .all(|c| c == '-' || "KQkqABCDEFGHabcdefgh".contains(c)),
        3 => word == "-" || (word.len() == 2 && word.as_bytes()[1].is_ascii_digit()),
        _ => word.parse::<u32>().is_ok(),
    };
    let checks = |word: &str| {
        word.strip_prefix('+')
            .unwrap_or(word)
            .split_once('+')
            .is_some_and(|counts| [counts.0, counts.1].iter().all(|n| n.parse::<u8>().is_ok()))
    };
    let mut fields: Vec<&str> = Vec::new();
    let mut taken = 1;
    for word in &words[at + 1..] {
        if fields.is_empty() {
            fields.extend(word.split_whitespace());
        } else {
            let counts_checks = fields.iter().any(|field| checks(field));
            let more_checks = fields.len() >= 4 && !counts_checks && checks(word);
            let plain = fields.len() - usize::from(counts_checks);
            if !more_checks && (plain >= 6 || !field(plain, word)) {
                break;
            }
            fields.push(word);
        }
        taken += 1;
    }
    if fields.is_empty() {
        return Err("--fen needs a position.".into());
    }
    let mut rest = words.to_vec();
    rest.drain(at..at + taken);
    Ok((Some(fields.join(" ")), rest))
}

fn playable_fen(variant: Variant, fen: &str) -> Result<String, String> {
    let fen = fen.trim();
    let setup = Setup {
        variant,
        fen: fen.to_string(),
    };
    if setup.startable() {
        Ok(setup.fen)
    } else {
        Err(format!("Not a playable position: {fen}"))
    }
}

pub fn local_variant(words: &[String]) -> Result<Option<Variant>, String> {
    match words {
        [] => Ok(None),
        [word] => variant_named(word).map(Some).ok_or_else(|| {
            format!(
                "Unknown variant {word}. Choose one of {}.",
                kchess_domain::variant::VARIANTS.join(", ")
            )
        }),
        [_, other, ..] => Err(format!("Unexpected argument {other}.")),
    }
}

async fn computer_game(
    core: &CoreClient,
    saved: Option<ComputerSession>,
    level: Option<EngineLevel>,
    variant: Option<Variant>,
) -> Result<Game, String> {
    let mut saved: Option<computer::Saved> = saved.map(computer::Saved::from);
    if let Some(level) = level {
        saved.get_or_insert_default().level = Some(level);
    }

    core.request(calls::ResumeOnline {}).await?;
    let played_by_fairy_stockfish = variant.is_some_and(|variant| !variant.standard_rules());
    let engine = core.request(calls::EngineStatus { variant: None }).await?;
    if !played_by_fairy_stockfish && !engine.ready {
        return Err("Stockfish is unavailable. Install an engine or pass --engine.".into());
    }
    let host = Host {
        now: 0.0,
        allowed: true,
        ready: true,
    };
    let game = ComputerGame::resume(saved, &host).map_err(|e| e.message())?;
    Ok(Game::Computer(ComputerController::new(
        SessionId::new(1),
        game,
    )))
}

enum Typed {
    Quit,
    Skip,
    Refresh,
}

impl Session<'_> {
    async fn typed(&mut self, command: &str) -> Typed {
        match command {
            "" => Typed::Skip,
            "quit" => Typed::Quit,
            "status" => Typed::Refresh,
            "pgn" => {
                match self.pgn() {
                    Ok(pgn) => crate::print_json(&ShownPgn { pgn }),
                    Err(cause) => eprintln!("{cause}"),
                }
                Typed::Skip
            }
            command => {
                match self.command(command).await {
                    Ok(true) => {}
                    Ok(false) => eprintln!("Illegal move or game unavailable."),
                    Err(cause) => eprintln!("{cause}"),
                }
                Typed::Refresh
            }
        }
    }

    async fn play(&mut self, events: &mut Events) {
        let mut wait = Wait::new(events)
            .typed()
            .ticking(Duration::from_millis(100));
        loop {
            match wait.next().await {
                Next::Tick => {
                    if self.expire().await {
                        self.persist().await;
                        self.show();
                    }
                }
                Next::Line(line) => {
                    match self.typed(&line).await {
                        Typed::Quit => break,
                        Typed::Skip => continue,
                        Typed::Refresh => {}
                    }
                    crate::told_if_failed("The computer's turn", self.computer_turn().await);
                    self.persist().await;
                    self.show();
                }
                Next::Event(_) => {}
                Next::Interrupted | Next::Closed | Next::InputEnded => break,
            }
        }
    }
}

pub async fn interactive(
    core: &CoreClient,
    events: &mut Events,
    computer: bool,
    level: Option<EngineLevel>,
    color: Option<ColorChoice>,
    variant: Option<Variant>,
    fen: Option<String>,
) -> Result<(), String> {
    let library = core.request(calls::Library {}).await?;
    let mut sessions = library.sessions;
    let started = Instant::now();
    let based_on = if computer {
        (
            SessionKind::Computer,
            sessions.computer.clone().map(SessionDocument::Computer),
        )
    } else {
        (
            SessionKind::Local,
            sessions.local.clone().map(SessionDocument::Local),
        )
    };
    let game = if computer {
        computer_game(core, sessions.computer.take(), level, variant).await?
    } else {
        Game::Local(
            LocalGame::resume(sessions.local.take().map(local::Saved::from), 0.0)
                .map_err(|e| e.message())?,
        )
    };
    let kind = if computer {
        HistoryKind::Computer
    } else {
        HistoryKind::Board
    };
    let identity = sessions.take_identity(kind);
    let games = library.games;
    let (history, writes) = HistoryPlace::new(kind, identity, true, None, false, &games);
    let mut session = Session {
        core,
        game,
        search: None,
        history,
        games,
        started,
        failed: false,
        based_on: Some(based_on),
    };
    session.written(writes).await;
    if level.is_some() {
        session.choose_stockfish().await?;
    }
    if let Some(color) = color.filter(|_| computer) {
        session.choose_color(color).await?;
    }
    if variant.is_some() || fen.is_some() {
        let variant = variant.unwrap_or(Variant::Standard);
        session.choose_setup(variant, fen.as_deref()).await?;
    }
    session.show();
    session.computer_turn().await?;

    session.play(events).await;
    if let Game::Computer(_) = session.game {
        crate::told_if_failed(
            "Stopping the engine",
            core.request(calls::StopEngine {}).await,
        );
    }
    session.persist().await;
    if session.failed {
        return Err("Some changes could not be saved.".into());
    }
    Ok(())
}
