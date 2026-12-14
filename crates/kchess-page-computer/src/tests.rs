use std::time::Duration;

use gpui_kit::test::TestWindowExt as _;
use kchess_contracts::calls;
use kchess_contracts::types::{EngineManaged, EngineStatus, SessionDocument, SessionKind};
use kchess_domain::games::Host;
use kchess_domain::games::computer::ComputerGame;
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_app::scripted::Script;
use kchess_ui_board::board::BoardEvent;
use kchess_ui_board::testing::{PageWindow, Started};
use kchess_ui_nav::link::Link;
use shakmaty::Color;

use super::ComputerPage;

const PLAN: [&str; 6] = ["e2e4", "e7e5", "d2d4", "b8c6", "g1f3", "g8f6"];

fn engine_status(ready: bool) -> EngineStatus {
    EngineStatus {
        ready,
        path: String::new(),
        bundled: true,
        managed: EngineManaged {
            installed: false,
            path: String::new(),
            version: None,
            bytes: 0,
        },
        can_download: false,
        identity: ready.then(|| "stockfish".into()),
    }
}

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
    assert!(computer.read(ComputerPage::takes_moves));
    assert!(!computer.enabled("takeback"));
    computer.click_square("e2", true);
    computer.click_square("e4", true);
    assert_eq!(computer.moves(), ["e4", "e5"]);
    let asked = computer.script.calls::<calls::BestMove>();
    assert_eq!(asked.len(), 1, "one search, after your move");
    assert_eq!(asked[0][0], serde_json::json!(["e2e4"]));
    assert!(computer.enabled("takeback"));
    assert!(computer.read(ComputerPage::takes_moves), "your move again");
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
    assert!(!computer.read(ComputerPage::takes_moves));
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
    assert!(computer.read(ComputerPage::takes_moves));
    assert_eq!(computer.script.count::<calls::BestMove>(), 0, "your move");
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
    assert!(computer.read(ComputerPage::takes_moves));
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
    assert!(computer.read(ComputerPage::takes_moves));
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
            let chosen = super::Chosen {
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
