use super::Action;
use super::Engine;
use gpui_kit::test::TestQueryExt as _;
use kchess_ui_board::live_game::Pause;
use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::calls;
use kchess_contracts::types::{SessionDocument, SessionKind};
use kchess_domain::games::Host;
use kchess_domain::games::computer::ComputerGame;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::fixtures::engine_status;
use kchess_ui_app::scripted::Script;
use kchess_ui_board::board::BoardEvent;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use shakmaty::Color;

use super::ComputerPage;

const PLAN: [&str; 6] = ["e2e4", "e7e5", "d2d4", "b8c6", "g1f3", "g8f6"];

fn saved_game(plies: usize) -> SessionDocument {
    let host = Host {
        now: 0.,
        allowed: true,
        ready: true,
    };
    let mut game = ComputerGame::resume(None, &host).expect("a new game");
    for (ply, uci) in PLAN.iter().take(plies).enumerate() {
        if ply % 2 == 0 {
            let (played, _) = game.play(uci, &host);
            assert!(played, "{uci} is yours to play");
        } else {
            let request = game.search_start(&host).expect("the computer's turn");
            game.search_reply(&request, uci, &host);
        }
    }
    SessionDocument::Computer(game.session(0.))
}

fn script_core(script: &Script, saved: Option<SessionDocument>) {
    script
        .on::<calls::Session>(move |call| {
            Ok(saved.clone().filter(|_| call.kind == SessionKind::Computer))
        })
        .answer::<calls::EngineStatus>(engine_status(true))
        .on::<calls::BestMove>(|call| {
            PLAN.get(call.moves.len())
                .map(|uci| uci.to_string())
                .ok_or_else(|| {
                    kchess_contracts::CoreError::new(kchess_contracts::said::Said::data(
                        "no move planned",
                    ))
                })
        })
        .answer::<calls::StopEngine>(())
        .answer::<calls::SaveSession>(())
        .answer::<calls::SaveArchivedGame>(())
        .answer::<calls::PlayedGames>(Vec::new())
        .answer::<calls::RecordNotification>(Vec::new());
}

struct Computer(PageWindow<ComputerPage>);

impl Computer {
    fn play(&mut self, uci: &str) {
        let board = self.read(|page| page.board.clone());
        let uci = uci.to_string();
        self.app.cx().update(|cx| {
            board.update(cx, |_, cx| cx.emit(BoardEvent::Move(uci)));
        });
        self.settle();
    }

    fn moves(&mut self) -> Vec<String> {
        self.drawn(|window, _| {
            (0usize..)
                .map_while(|index| window.try_find(("move", index)))
                .filter_map(|cell| cell.label().map(str::to_string))
                .collect()
        })
    }

    fn saved(&mut self) {
        self.wait(kchess_ui_board::game::session::SAVE_DELAY + Duration::from_millis(1));
    }

    fn say(&mut self, text: &str) -> String {
        self.update(|page, window, cx| {
            let heard = page.voice.control.hear_clearly(text);
            page.voice_heard(&heard, window, cx)
        });
        self.app.cx().run_until_parked();
        self.read(|page| page.voice.control.feedback.clone())
            .expect("a phrase is answered")
            .to_string()
    }

    fn act(&mut self, action: Action) {
        self.on_page(|page, window, cx| page.act(action, window, cx));
    }
}

impl std::ops::Deref for Computer {
    type Target = PageWindow<ComputerPage>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl std::ops::DerefMut for Computer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Computer {
    open_with(cx, None, |_| {})
}

fn open_with(
    cx: &mut gpui_kit::TestAppContext,
    saved: Option<SessionDocument>,
    change: impl FnOnce(&Script),
) -> Computer {
    let (mut app, script) = Started::scripted(cx);
    script_core(&script, saved);
    change(&script);
    app.with_window(|_, cx| {
        kchess_ui_app::played::init(&kchess_contracts::types::Library::default(), cx)
    });
    let size = gpui_kit::size(gpui_kit::px(1200.), gpui_kit::px(1400.));
    let mut computer =
        Computer(PageWindow::open(app, script, size, ComputerPage::new).with_next_frame());
    computer.settle();
    computer.drawn(|_, _| ());
    computer
}

#[gpui_kit::test]
fn a_clicked_move_is_played_and_the_engine_replies(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    assert!(computer.read(ComputerPage::interactive));
    assert!(!computer.enabled("takeback"));
    computer.click_square("e2", true);
    computer.click_square("e4", true);
    assert_eq!(computer.moves(), ["e4", "e5"]);
    let asked = computer.script.calls::<calls::BestMove>();
    assert_eq!(asked.len(), 2, "the engine opened, then one search");
    assert_eq!(asked[0][0], serde_json::json!([]));
    assert_eq!(asked[1][0], serde_json::json!(["e2e4"]));
    assert!(computer.enabled("takeback"));
    assert!(computer.read(ComputerPage::interactive), "your move again");
}

#[gpui_kit::test]
fn the_computers_moves_and_the_result_are_spoken(cx: &mut gpui_kit::TestAppContext) {
    use kchess_ui_board::speech::Spoken;
    let mut computer = open(cx);
    computer.app.with_window(|_, cx| {
        kchess_ui_app::settings::change(cx, |settings| {
            settings.frontend.speak_moves = kchess_contracts::types::SpeakMoves::Opponent;
        });
        cx.set_global(Spoken::default());
    });
    computer.play("e2e4");
    computer.click("resign");
    computer.click("ok");
    let spoken = computer
        .app
        .with_window(|_, cx| cx.global::<Spoken>().0.clone());
    assert_eq!(spoken, ["E 5", "You lost"]);
}

#[gpui_kit::test]
fn resigning_asks_first_then_ends_the_game(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.click("resign");
    computer.click("cancel");
    assert!(computer.shows("resign"), "cancelling kept the game going");
    assert!(computer.read(|page| page.game().result().is_none()));

    computer.click("resign");
    computer.click("ok");
    assert!(computer.read(|page| page.game().result().is_some()));
    assert!(
        !computer.shows("resign"),
        "a finished game cannot be resigned"
    );
    assert!(computer.shows("review-game"));
    assert!(!computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn the_game_is_saved_as_it_changes(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.saved();
    let sessions = computer.script.calls::<calls::SaveSession>();
    let last = sessions
        .iter()
        .rev()
        .find(|args| args[0] == "computer")
        .expect("the computer game saved");
    let saved = last[1].to_string();
    assert!(saved.contains("e2e4") && saved.contains("e7e5"), "{saved}");
    assert!(computer.script.count::<calls::SaveArchivedGame>() > 0);
    let kept = computer.app.with_window(|_, cx| {
        cx.global::<kchess_ui_app::played::PlayedHandle>()
            .0
            .read(cx)
            .games()
            .first()
            .map(|game| game.moves.clone())
    });
    assert_eq!(kept, Some(vec!["e2e4".to_string(), "e7e5".to_string()]));
}

#[gpui_kit::test]
fn a_game_played_to_its_end_is_kept_once(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.saved();
    computer.click("resign");
    computer.click("ok");
    computer.saved();
    let archived = computer.script.calls::<calls::SaveArchivedGame>();
    let ids: std::collections::BTreeSet<String> = archived
        .iter()
        .map(|args| args[0]["id"].to_string())
        .collect();
    assert!(archived.len() > 1, "{archived:?}");
    assert_eq!(ids.len(), 1, "{ids:?}");
    let kept = computer.app.with_window(|_, cx| {
        cx.global::<kchess_ui_app::played::PlayedHandle>()
            .0
            .read(cx)
            .games()
            .iter()
            .map(|game| game.result)
            .collect::<Vec<_>>()
    });
    assert_eq!(kept, [kchess_domain::result::GameResult::BlackWins]);
}

#[gpui_kit::test]
fn an_unfinished_game_is_resumed(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, Some(saved_game(2)), |_| {});
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert!(computer.read(ComputerPage::interactive));
    let asked = computer.script.calls::<calls::BestMove>();
    assert_eq!(asked.len(), 1, "the engine opened while you think");
    assert_eq!(asked[0][0], serde_json::json!(["e2e4", "e7e5"]));
    computer.play("d2d4");
    assert_eq!(computer.moves(), ["e4", "e5", "d4", "Nc6"]);
}

#[gpui_kit::test]
fn a_saved_game_goes_on_from_its_last_legal_move(cx: &mut gpui_kit::TestAppContext) {
    let SessionDocument::Computer(mut session) = saved_game(2) else {
        unreachable!("a computer game")
    };
    session
        .moves
        .extend(["e2e5".to_string(), "g1f3".to_string()]);
    session.ply = session.moves.len();
    let mut computer = open_with(cx, Some(SessionDocument::Computer(session)), |_| {});
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert!(computer.read(ComputerPage::interactive));
    computer.play("d2d4");
    assert_eq!(computer.moves(), ["e4", "e5", "d4", "Nc6"]);
}

#[gpui_kit::test]
fn a_position_sent_by_link_asks_before_replacing_a_game(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let fen = "rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1";
    let setup = Setup {
        variant: Variant::Standard,
        fen: fen.into(),
    };
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup), window, cx)
    });
    computer.app.cx().run_until_parked();
    computer.click("cancel");
    assert_eq!(computer.moves(), ["e4", "e5"], "the game in progress stays");
    let setup = Setup {
        variant: Variant::Standard,
        fen: fen.into(),
    };
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup), window, cx)
    });
    computer.app.cx().run_until_parked();
    computer.click("ok");
    assert!(computer.moves().is_empty());
    assert_eq!(computer.read(|page| page.setup_fen()), fen);
    assert_eq!(computer.read(ComputerPage::user_color), Color::Black);
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn the_export_menu_copies_the_pgn_and_the_fen(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let copied = |computer: &mut Computer, item: &str| {
        computer.click("computer-export");
        computer.click_label(item);
        computer
            .app
            .cx()
            .read_from_clipboard()
            .and_then(|item| item.text())
    };
    let pgn = copied(&mut computer, "Copy PGN").expect("a copied PGN");
    assert!(pgn.contains("1. e4 e5"), "{pgn}");
    assert_eq!(
        copied(&mut computer, "Copy FEN").as_deref(),
        Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
    );
}

#[gpui_kit::test]
fn a_missing_engine_offers_to_download_stockfish_or_choose_one(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.answer::<calls::EngineStatus>(engine_status(false));
    });
    assert!(computer.shows_label(kchess_ui_nav::engine_setup::TITLE.as_str()));
    computer.click("engine-setup-choose");
    assert_eq!(
        *computer.shell.opened.borrow(),
        ["Settings", "Settings:Engine"]
    );
    computer.click("engine-setup-download");
    assert_eq!(
        *computer.shell.opened.borrow(),
        [
            "Settings",
            "Settings:Engine",
            "Settings",
            "Settings:Engine",
            "Settings:DownloadStockfish"
        ]
    );
}

#[gpui_kit::test]
fn an_opening_lookup_for_a_game_given_up_starts_no_search(cx: &mut gpui_kit::TestAppContext) {
    use kchess_domain::games::computer::Opponent;
    let mut computer = open_with(cx, None, |script| {
        script
            .fail::<calls::PositionLookup>("no explorer")
            .answer::<calls::HumanMove>("e2e4".into());
    });
    let held = computer.script.hold::<calls::PositionLookup>();
    let page = computer.page.clone();
    computer.in_window(|window, cx| {
        page.update(cx, |page, cx| {
            let chosen = super::NewGame {
                setup: Setup::standard(),
                clock: None,
                color: Color::Black,
                level: page.game().level(),
                opponent: Opponent::People(1600),
            };
            page.begin(chosen, window, cx);
        });
    });
    computer.settle();
    assert_eq!(computer.script.count::<calls::PositionLookup>(), 1);
    let page = computer.page.clone();
    computer.in_window(|_, cx| page.update(cx, |page, cx| page.switch_sides(cx)));
    held.release();
    computer.settle();
    assert_eq!(
        computer.script.count::<calls::HumanMove>(),
        0,
        "nobody waits for a move in the game given up"
    );
}

const CHESS960: &str = "1rk4r/pppppppp/8/8/8/8/PPPPPPPP/1RK4R w HBhb - 0 1";

#[gpui_kit::test]
fn a_new_game_is_played_at_the_level_and_side_asked(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let level = computer.read(|page| page.levels.last().copied().expect("a level"));
    computer.in_window(|window, cx| {
        super::play_level(level, super::ColorChoice::Black, window, cx);
    });
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4"]);
    assert_eq!(computer.read(|page| page.user_color()), Color::Black);
    assert_eq!(computer.read(|page| page.game().level()), level);
    let asked = computer.script.calls::<calls::BestMove>();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0][1].as_str(), Some(level.as_str()), "{asked:?}");
    assert!(computer.read(ComputerPage::interactive));

    assert_eq!(*computer.shell.opened.borrow(), ["Computer"]);
}

#[gpui_kit::test]
fn a_dragged_move_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.drag_square("d2", "d4", true);
    assert_eq!(computer.moves()[0], "d4");
}

#[gpui_kit::test]
fn a_typed_move_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.click_label("Enter a chess move in SAN or UCI");
    computer.type_text("e4");
    computer.press("enter");
    assert_eq!(computer.moves(), ["e4", "e5"]);
}

#[gpui_kit::test]
fn an_illegal_move_is_not_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.click_square("e2", true);
    computer.click_square("e5", true);
    assert!(computer.moves().is_empty());
    computer.play("e2e5");
    assert!(computer.moves().is_empty());
    assert_eq!(
        computer.script.count::<calls::BestMove>(),
        1,
        "only the engine opened"
    );
}

#[gpui_kit::test]
fn a_game_the_player_starts_opens_the_engine_before_their_move(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.act(Action::NewGame);
    computer.settle();
    let asked = computer.script.calls::<calls::BestMove>();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0][0], serde_json::json!([]));
    assert_eq!(asked[0][2]["movetime"], 50, "the shortest search");
    assert!(computer.moves().is_empty(), "its answer is not played");
    assert!(!computer.read(ComputerPage::thinking));
    assert!(computer.read(ComputerPage::interactive));

    let level = computer.read(|page| page.game().level());
    computer.in_window(|window, cx| {
        super::play_level(level, super::ColorChoice::White, window, cx);
    });
    computer.settle();
    assert_eq!(computer.script.count::<calls::BestMove>(), 2);
}

#[gpui_kit::test]
fn a_page_only_looked_at_opens_no_engine_until_the_board_is_touched(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut computer = open(cx);
    assert_eq!(computer.script.count::<calls::BestMove>(), 0);
    computer.click_square("e2", true);
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
    computer.click_square("d2", true);
    assert_eq!(computer.script.count::<calls::BestMove>(), 1, "once a game");
}

#[gpui_kit::test]
fn an_engine_that_fails_to_open_early_is_said_only_when_its_move_is_due(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut computer = open_with(cx, None, |script| {
        script.fail::<calls::BestMove>("The engine stopped");
    });
    let checks = computer.script.count::<calls::EngineStatus>();
    computer.click_square("e2", true);
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
    assert!(computer.read(|page| page.error.is_none()));
    assert_eq!(computer.script.count::<calls::EngineStatus>(), checks);
    computer
        .script
        .on::<calls::BestMove>(|_| Ok(PLAN[1].to_string()));
    computer.click_square("e4", true);
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert!(computer.read(|page| page.error.is_none()));
}

#[gpui_kit::test]
fn the_computer_moves_first_when_you_switch_to_black(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.click("flip");
    assert_eq!(computer.moves(), ["e4"]);
    computer.click_square("e7", false);
    computer.click_square("e5", false);
    assert_eq!(computer.moves(), ["e4", "e5", "d4"]);
}

#[gpui_kit::test]
fn take_back_undoes_your_move(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    assert_eq!(computer.moves(), ["e4", "e5"]);
    computer.click("takeback");
    assert!(computer.moves().is_empty());
    assert!(!computer.enabled("takeback"));
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn a_takeback_while_the_engine_thinks_stops_its_search(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let held = computer.script.hold::<calls::BestMove>();
    computer.play("e2e4");
    assert!(computer.read(ComputerPage::thinking));
    assert_eq!(computer.script.count::<calls::StopEngine>(), 0);
    computer.act(Action::TakeBack);
    assert_eq!(computer.script.count::<calls::StopEngine>(), 1);
    drop(held);
    computer.app.cx().run_until_parked();
    assert!(computer.moves().is_empty(), "the late answer is not played");
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn s_switches_sides_once_asked(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.on_page(|page, window, cx| window.focus(&page.focus, cx));
    computer.press("s");
    computer.click("cancel");
    assert_eq!(
        computer.read(|page| page.user_color()),
        shakmaty::Color::White
    );
    computer.press("s");
    computer.click("ok");
    assert_eq!(
        computer.read(|page| page.user_color()),
        shakmaty::Color::Black
    );
}

#[gpui_kit::test]
fn new_game_asks_first_then_clears_the_board(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.click("new-game");
    computer.click("cancel");
    assert_eq!(computer.moves(), ["e4", "e5"]);
    computer.click("new-game");
    computer.click("ok");
    assert!(computer.moves().is_empty());
}

#[gpui_kit::test]
fn moves_can_be_stepped_through(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    assert!(!computer.enabled("chevron-right"));
    computer.click("skip-back");
    assert!(!computer.enabled("skip-back"));
    assert!(
        !computer.read(ComputerPage::interactive),
        "not at the latest move"
    );
    computer.click("chevron-right");
    assert_eq!(computer.read(ComputerPage::ply), 1);
    computer.click("skip-forward");
    assert_eq!(computer.read(ComputerPage::ply), 2);
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn commands_said_aloud_take_back_and_resign(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    computer.say("take back");
    assert!(computer.moves().is_empty());

    computer.play("d2d4");
    computer.say("resign");
    assert!(computer.shows("cancel"));
    computer.say("cancel");
    assert!(!computer.shows("cancel"));
    assert!(computer.shows("resign"), "cancelling kept the game going");
    computer.say("resign");
    assert!(computer.shows("cancel"));
    computer.say("confirm");
    assert!(!computer.shows("resign"));
    assert!(computer.read(|page| page.game().result().is_some()));
}

#[gpui_kit::test]
fn a_command_said_aloud_is_answered_by_what_it_did(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    assert_eq!(computer.say("take back"), "Nothing to take back");
    assert_eq!(computer.say("resign"), "No moves yet");
    assert!(!computer.shows("cancel"), "no game to resign");
    assert_eq!(computer.say("new game"), "Done");
    assert_eq!(computer.say("switch sides"), "Done");
    assert!(!computer.shows("cancel"), "no game to lose");
    assert!(computer.read(|page| page.user_color() == Color::Black));
    assert_eq!(computer.moves(), ["e4"]);
    assert_eq!(computer.say("take back"), "Nothing to take back");

    computer.play("e7e5");
    assert_eq!(
        computer.say("new game"),
        "Start a new game? Say “confirm” or “cancel”."
    );
    assert!(computer.shows("cancel"));
    computer.say("cancel");
    computer.act(Action::Resign);
    computer.click("ok");
    let over = "The game is over. Say “new game” to play again.";
    assert_eq!(computer.say("resign"), over);
    assert!(!computer.shows("cancel"), "a finished game is not resigned");
    assert_eq!(computer.say("new game"), "Done");
    assert!(computer.read(|page| page.game().result().is_none()));
}

#[gpui_kit::test]
fn a_game_resumed_on_the_computers_turn_asks_the_engine(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, Some(saved_game(1)), |_| {});
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
}

#[gpui_kit::test]
fn no_move_is_taken_before_the_saved_game_is_restored(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.update(|page, _, _| kchess_ui_board::game::session::Resumes::saver(page).forget());
    computer.click_square("e2", true);
    computer.click_square("e4", true);
    assert!(computer.moves().is_empty());
    assert!(!computer.read(ComputerPage::interactive));
    computer.update(|page, window, cx| {
        kchess_ui_board::game::session::SessionSaver::answer(page, window, cx)
    });
    computer.app.cx().run_until_parked();
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn a_position_sent_by_link_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let setup = kchess_ui_board::game::setup_from_fen(CHESS960);
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup.clone()), window, cx)
    });
    computer.app.cx().run_until_parked();
    assert_eq!(
        *computer.shell.opened.borrow(),
        [format!("Computer:{:?}", Link::PlayComputerFrom(setup))]
    );
    assert_eq!(
        computer.read(|page| (page.setup_variant(), page.setup_fen())),
        (Variant::Chess960, CHESS960.to_string())
    );
    assert_eq!(computer.read(ComputerPage::user_color), Color::White);
    assert!(computer.read(ComputerPage::interactive));
    computer.click_label("Enter a chess move in SAN or UCI");
    computer.type_text("O-O-O");
    computer.press("enter");
    assert_eq!(computer.moves()[0], "O-O-O");
}

#[gpui_kit::test]
fn a_position_that_cannot_be_played_only_opens_the_page(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let setup = Setup {
        variant: Variant::Standard,

        fen: "8/8/8/8/8/8/8/8 w - - 0 1".into(),
    };
    computer.in_window(|window, cx| {
        kchess_ui_nav::link::follow(Link::PlayComputerFrom(setup), window, cx)
    });
    computer.app.cx().run_until_parked();
    assert!(!computer.shows("cancel"), "nothing to ask");
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert_eq!(
        computer.read(|page| page.setup_variant()),
        Variant::Standard
    );
}

#[gpui_kit::test]
fn a_missing_engine_is_said_and_checked_again(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.answer::<calls::EngineStatus>(engine_status(false));
    });
    assert!(computer.read(|page| page.engine == Engine::Missing));
    assert!(computer.shows_label("Stockfish isn't set up"));
    assert!(!computer.read(ComputerPage::interactive));
    computer.play("e2e4");
    assert!(computer.moves().is_empty());

    computer
        .script
        .answer::<calls::EngineStatus>(engine_status(true));
    computer.click("check-engine");
    assert!(computer.read(|page| page.engine == Engine::Ready));
    assert!(!computer.shows("check-engine"));
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn a_failed_search_is_said_and_tried_again(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.fail::<calls::BestMove>("The engine stopped");
    });
    let checks = computer.script.count::<calls::EngineStatus>();
    let check = computer.script.hold::<calls::EngineStatus>();
    computer.play("e2e4");
    assert_eq!(computer.moves(), ["e4"]);
    assert!(
        computer.read(
            |page| page.error == Some(kchess_contracts::said::Said::data("The engine stopped"))
        )
    );
    assert!(computer.read(|page| page.engine == Engine::Checking));
    assert!(!computer.read(ComputerPage::thinking));
    assert_eq!(computer.script.count::<calls::EngineStatus>(), checks + 1);

    computer
        .script
        .on::<calls::BestMove>(|_| Ok(PLAN[1].to_string()));
    drop(check);
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert!(computer.read(|page| page.error.is_none()));
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn searches_that_keep_failing_wait_for_try_again(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.fail::<calls::BestMove>("The engine stopped");
    });
    assert!(!computer.shows("try-again"));
    computer.play("e2e4");
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4"]);
    assert_eq!(
        computer.script.count::<calls::BestMove>(),
        2,
        "one search, one retry"
    );
    assert!(computer.read(|page| page.engine == Engine::Ready));
    assert!(
        computer.read(
            |page| page.error == Some(kchess_contracts::said::Said::data("The engine stopped"))
        )
    );
    assert!(computer.shows("try-again"));
    assert!(!computer.read(ComputerPage::thinking));

    computer
        .script
        .on::<calls::BestMove>(|_| Ok(PLAN[1].to_string()));
    computer.click("try-again");
    computer.app.cx().run_until_parked();
    assert_eq!(computer.moves(), ["e4", "e5"]);
    assert_eq!(computer.script.count::<calls::BestMove>(), 3);
    assert!(!computer.shows("try-again"));
    assert!(computer.read(|page| page.error.is_none()));
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn a_failed_search_with_the_engine_gone_shows_it_missing(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open_with(cx, None, |script| {
        script.fail::<calls::BestMove>("The engine stopped");
    });
    computer
        .script
        .answer::<calls::EngineStatus>(engine_status(false));
    computer.play("e2e4");
    assert_eq!(computer.moves(), ["e4"]);
    assert!(computer.read(|page| page.engine == Engine::Missing));
    assert!(computer.shows("check-engine"));
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
    assert!(!computer.read(ComputerPage::thinking));
}

#[gpui_kit::test]
fn an_earlier_engine_check_does_not_stop_a_new_game(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.update(|page, _, cx| {
        page.engine = Engine::Checking;
        let earlier = page.engine_checks.start();
        let later = page.engine_checks.start();
        page.engine_checked(later, true, cx);
        page.engine_checked(earlier, false, cx);
    });
    assert!(computer.read(|page| page.engine == Engine::Ready));
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn a_live_game_holds_the_engine_back(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.pause(Some(Pause::LiveGame));
    assert!(!computer.read(ComputerPage::interactive));
    computer.act(Action::NewGame);
    computer.click_square("e2", true);
    computer.play("e2e4");
    assert!(computer.moves().is_empty(), "no move while a game is live");

    computer.update(|page, _, cx| page.switch_sides(cx));
    computer.app.cx().run_until_parked();
    assert_eq!(computer.script.count::<calls::BestMove>(), 0);
    computer.pause(None);
    assert_eq!(computer.script.count::<calls::BestMove>(), 1);
    assert_eq!(computer.moves(), ["e4"]);
    assert!(computer.read(ComputerPage::interactive));
}

#[gpui_kit::test]
fn a_live_game_stops_a_search_under_way(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    let held = computer.script.hold::<calls::BestMove>();
    computer.play("e2e4");
    assert!(computer.read(ComputerPage::thinking));
    computer.pause(Some(Pause::LiveGame));
    assert_eq!(computer.script.count::<calls::StopEngine>(), 1);
    drop(held);
    computer.app.cx().run_until_parked();
    assert_eq!(
        computer.moves(),
        ["e4"],
        "the stopped search's move is not played"
    );
}

#[gpui_kit::test]
fn game_options_play_the_side_picked(cx: &mut gpui_kit::TestAppContext) {
    let side = |window: &mut gpui_kit::Window| {
        window
            .try_find_by_label("You play")
            .and_then(|select| select.value().map(str::to_string))
    };
    let mut computer = open(cx);
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| side(window)).as_deref(),
        Some("White")
    );
    computer.click_label("You play");
    computer.press("down");
    computer.press("enter");
    assert_eq!(
        computer.drawn(|window, _| side(window)).as_deref(),
        Some("Black")
    );
    computer.click("start-game");
    assert!(!computer.shows("start-game"));

    assert_eq!(computer.moves(), ["e4"]);
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| side(window)).as_deref(),
        Some("Black")
    );
}

#[gpui_kit::test]
fn game_options_play_the_clock_picked(cx: &mut gpui_kit::TestAppContext) {
    let clock = |window: &mut gpui_kit::Window| {
        window
            .try_find_by_label("Clock")
            .and_then(|select| select.value().map(str::to_string))
    };
    let mut computer = open(cx);
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| clock(window)).as_deref(),
        Some("∞")
    );
    computer.click_label("Clock");
    computer.press("down");
    computer.press("enter");
    assert_eq!(
        computer.drawn(|window, _| clock(window)).as_deref(),
        Some("3+2")
    );
    computer.click("start-game");
    assert!(!computer.shows("start-game"));
    assert!(computer.read(|page| page.game().timed()));
    computer.click("game-options");
    assert_eq!(
        computer.drawn(|window, _| clock(window)).as_deref(),
        Some("3+2")
    );
}

#[gpui_kit::test]
fn the_computers_move_is_announced(cx: &mut gpui_kit::TestAppContext) {
    let mut computer = open(cx);
    computer.play("e2e4");
    let announced = computer.script.calls::<calls::RecordNotification>();
    assert_eq!(announced.len(), 1, "{announced:?}");
    let entry = &announced[0][0];
    assert_eq!(entry["title"], "Stockfish moved");
    assert_eq!(entry["body"], "e5. Your move.");
    assert_eq!(entry["link"]["kind"], "computerGame");
}

#[gpui_kit::test]
fn game_options_start_a_variant_from_a_position(cx: &mut gpui_kit::TestAppContext) {
    let value = |window: &mut gpui_kit::Window, label: &str| {
        window
            .try_find_by_label(label)
            .and_then(|field| field.value().map(str::to_string))
    };
    let mut computer = open(cx);
    computer.click("game-options");
    computer.click(("start", 2usize));

    computer
        .app
        .cx()
        .executor()
        .advance_clock(Duration::from_secs(1));
    computer.click_label("Choose a variant");

    for _ in 0..6 {
        computer.press("down");
    }
    computer.press("enter");
    let fen = "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3";
    computer.click_label("Start from a FEN (optional)");
    computer.type_text("not-a-fen");
    assert!(!computer.enabled("start-game"));
    computer.press("secondary-a");
    computer.type_text(fen);
    computer.click("start-game");

    computer
        .app
        .cx()
        .executor()
        .advance_clock(Duration::from_secs(1));
    assert!(!computer.shows("start-game"));
    assert_eq!(
        computer.read(|page| (page.setup_variant(), page.setup_fen())),
        (Variant::Crazyhouse, fen.to_string())
    );

    let asked = computer.script.calls::<calls::EngineStatus>();
    assert_eq!(
        asked.last().map(|args| args[0].clone()),
        Some(serde_json::json!("crazyhouse"))
    );

    computer.click("game-options");
    computer
        .app
        .cx()
        .executor()
        .advance_clock(Duration::from_secs(1));
    assert_eq!(
        computer
            .drawn(|window, _| value(window, "Choose a variant"))
            .as_deref(),
        Some("Crazyhouse")
    );
    assert_eq!(
        computer
            .drawn(|window, _| value(window, "Start from a FEN (optional)"))
            .as_deref(),
        Some(fen)
    );
    computer.click_label("Choose a variant");

    computer.press("up");
    computer.press("up");
    computer.press("enter");
    assert_eq!(
        computer
            .drawn(|window, _| value(window, "Choose a variant"))
            .as_deref(),
        Some("Horde")
    );
    assert!(
        computer
            .drawn(|window, _| value(window, "Start from a FEN (optional)"))
            .is_none_or(|value| value.is_empty())
    );
    assert!(computer.enabled("start-game"));
}

#[test]
fn the_variant_position_field_names_the_variant_in_the_chosen_language() {
    use kchess_ui::text::{Language, use_language_on_this_thread};
    use_language_on_this_thread(Some(Language::French));
    let shown = super::options::variant_placeholder(Some(Variant::KingOfTheHill));
    use_language_on_this_thread(None);
    assert_eq!(shown, "Départ Roi de la colline");
}
