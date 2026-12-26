use super::ExplorerEvent;
use super::FOLLOW_DELAY;
use super::Layout;
use super::PositionExplorer;
use super::Prefs;
use super::answers;
use super::category;
use super::database_heading;
use super::holds_variant;
use super::looked_up_variant;
use super::toggled;
use super::variants_only;
use crate::game::STANDARD_FEN;
use crate::game::is_username;
use crate::widgets::speed_label;
use gpui_kit::App;
use gpui_kit::AppContext as _;
use gpui_kit::Context;
use gpui_kit::Entity;
use gpui_kit::FocusHandle;
use gpui_kit::Focusable;
use gpui_kit::IntoElement;
use gpui_kit::ParentElement as _;
use gpui_kit::Render;
use gpui_kit::Styled as _;
use gpui_kit::Subscription;
use gpui_kit::Window;
use gpui_kit::component::input::InputState;
use kchess_contracts::CoreError;
use kchess_contracts::ErrorKind;
use kchess_contracts::calls;
use kchess_contracts::types::Account;
use kchess_contracts::types::AppData;
use kchess_contracts::types::DatabaseInfo;
use kchess_contracts::types::DatabaseSource;
use kchess_contracts::types::ExplorerGame;
use kchess_contracts::types::GameDbStatus;
use kchess_contracts::types::LookupMove;
use kchess_contracts::types::PositionLookup;
use kchess_contracts::types::ProfileArea;
use kchess_contracts::types::SavedLookup;
use kchess_contracts::types::{PositionLookupKind, Speed};
use kchess_domain::variant::Variant;
use kchess_ui_board::testing::Opened;
use kchess_ui_board::testing::PageWindow;
use kchess_ui_board::testing::RecordingBoard;
use kchess_ui_board::testing::Started;
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::Page;
use kchess_ui_nav::page::PageView;
use kchess_ui_nav::sections::Section;
use kchess_ui_nav::shell::Navigator;
use kchess_ui_nav::shell::Shell;
use kchess_ui_nav::swipe::Direction;
use shakmaty::Color;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::Mutex;

use serde_json::json;

#[test]
fn every_side_saves_as_a_view_preference() {
    for side in [None, Some(Color::White), Some(Color::Black)] {
        let prefs = Prefs {
            db_color: side,
            ..Prefs::default()
        };
        let saved = json!(prefs);
        assert!(
            saved
                .as_object()
                .unwrap()
                .values()
                .all(|value| !value.is_null()),
            "{saved}"
        );
        let read: Prefs = serde_json::from_value(saved).unwrap();
        assert_eq!(read.db_color, side);
    }
}

#[test]
fn stored_preferences_still_load() {
    let stored = json!({
        "kind": "player",
        "speeds": ["bullet", "correspondence"],
        "ratings": [1600.0, 2000.0],
        "player": "DrNykterstein",
        "color": "black",
        "since": "2020-01",
        "follow": true,
    });
    let prefs: Prefs = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(prefs.kind, PositionLookupKind::Player);
    assert_eq!(prefs.speeds, [Speed::Bullet, Speed::Correspondence]);
    assert_eq!(prefs.color, Color::Black);
    let mut saved = stored.clone();
    for (key, value) in [
        ("database", json!("")),
        ("dbPlayer", json!("")),
        ("minElo", json!(0)),
    ] {
        saved[key] = value;
    }
    assert_eq!(json!(prefs), saved);

    let odd: Prefs = serde_json::from_value(json!({
        "kind": "lichess",
        "speeds": ["blitz", "hyperBullet"],
        "color": "green",
    }))
    .unwrap();
    assert_eq!(odd.kind, PositionLookupKind::Opening);
    assert_eq!(odd.speeds, [Speed::Blitz]);
    assert_eq!(odd.color, Color::White);
    let empty: Prefs = serde_json::from_value(json!({ "speeds": "fast" })).unwrap();
    assert_eq!(empty.speeds, Vec::<Speed>::new());
    assert_eq!(speed_label(Speed::Correspondence), "Corr");
    assert_eq!(speed_label(Speed::UltraBullet), "UltraBullet");
}

#[gpui_kit::test]
fn a_lookup_for_another_database_does_not_land_on_the_player_tab(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (mut app, _script) = Started::scripted(cx);
    let (busy, stale) = app.with_window(|window, cx| {
        let explorer = cx.new(|cx| PositionExplorer::new(Layout::List, window, cx));
        explorer.update(cx, |explorer, cx| {
            explorer.lookup(Some(PositionLookupKind::Masters), false, None, cx);
            let asked = explorer.epoch.current();
            explorer.lookup(Some(PositionLookupKind::Player), false, None, cx);
            (explorer.busy, explorer.epoch.is_current(asked))
        })
    });
    assert!(!busy && !stale);
}

#[gpui_kit::test]
fn a_refusal_while_help_was_held_back_is_looked_up_again(cx: &mut gpui_kit::TestAppContext) {
    use kchess_contracts::{CoreError, ErrorKind};
    fn answer(
        explorer: &mut PositionExplorer,
        cause: CoreError,
        cx: &mut gpui_kit::Context<PositionExplorer>,
    ) {
        let answer: Result<(), CoreError> = Err(cause);
        explorer.refused.answered(
            &answer,
            |explorer| &mut explorer.refused,
            PositionExplorer::look_again,
            cx,
        );
    }
    let (mut app, _script) = Started::scripted(cx);
    app.wait_for_engine_help();

    let (explorer, asked) = app.with_window(|window, cx| {
        let explorer = cx.new(|cx| PositionExplorer::new(Layout::List, window, cx));
        let asked = explorer.update(cx, |explorer, cx| {
            answer(
                explorer,
                CoreError::new(kchess_contracts::said::Said::data("Held back."))
                    .with_kind(ErrorKind::Withheld),
                cx,
            );
            explorer.epoch.current()
        });
        (explorer, asked)
    });
    let looked_again = app.with_window(|_, cx| !explorer.read(cx).epoch.is_current(asked));
    assert!(looked_again, "no lookup made again");

    let asked = app.with_window(|_, cx| {
        explorer.update(cx, |explorer, cx| {
            answer(
                explorer,
                CoreError::new(kchess_contracts::said::Said::data("Lookup failed.")),
                cx,
            );
            explorer.epoch.current()
        })
    });
    assert!(app.with_window(|_, cx| explorer.read(cx).epoch.is_current(asked)));
}

#[test]
fn chess960_is_looked_up_as_standard_chess() {
    assert!(!variants_only(None));
    assert!(!variants_only(Some(Variant::Chess960)));
    assert!(variants_only(Some(Variant::Atomic)));
    for kind in [
        PositionLookupKind::Masters,
        PositionLookupKind::Tablebase,
        PositionLookupKind::Database,
    ] {
        assert!(answers(kind, Some(Variant::Chess960)), "{kind:?}");
        assert!(answers(kind, None), "{kind:?}");
    }
}

#[test]
fn a_variants_positions_are_answered_only_by_the_databases_that_hold_it() {
    assert!(answers(PositionLookupKind::Opening, Some(Variant::Horde)));
    assert!(answers(PositionLookupKind::Player, Some(Variant::Horde)));
    assert!(!answers(PositionLookupKind::Masters, Some(Variant::Horde)));
    assert!(!answers(PositionLookupKind::Database, Some(Variant::Horde)));

    assert!(answers(
        PositionLookupKind::Tablebase,
        Some(Variant::Atomic)
    ));
    assert!(answers(
        PositionLookupKind::Tablebase,
        Some(Variant::Antichess)
    ));
    assert!(!answers(
        PositionLookupKind::Tablebase,
        Some(Variant::Crazyhouse)
    ));
    assert!(!holds_variant(
        PositionLookupKind::Masters,
        Variant::Chess960
    ));
}

#[test]
fn a_lookup_names_the_variant_only_where_the_database_holds_it() {
    assert_eq!(
        looked_up_variant(PositionLookupKind::Opening, Some(Variant::Crazyhouse)),
        Some(Variant::Crazyhouse)
    );
    assert_eq!(
        looked_up_variant(PositionLookupKind::Masters, Some(Variant::Chess960)),
        None
    );
    assert_eq!(looked_up_variant(PositionLookupKind::Player, None), None);
}

#[test]
fn a_game_databases_heading_names_it_and_the_player_searched_for() {
    assert_eq!(database_heading(Some("Mine".into()), "  "), "Mine");
    assert_eq!(
        database_heading(Some("Mine".into()), " Carlsen "),
        "Mine · Carlsen"
    );
    assert_eq!(database_heading(None, ""), "Game database");
}

#[test]
fn the_grid_follows_every_move_and_offers_no_tablebase() {
    assert!(Layout::Grid.always_follows() && !Layout::List.always_follows());
    assert!(!Layout::Grid.offers(PositionLookupKind::Tablebase));
    assert!(Layout::Grid.offers(PositionLookupKind::Masters));
    assert!(Layout::List.offers(PositionLookupKind::Tablebase));
}

#[test]
fn a_tablebase_result_reads_from_either_side() {
    use kchess_contracts::types::TablebaseCategory as C;
    assert_eq!(category(Some(C::CursedWin), false), "cursed win");
    assert_eq!(category(Some(C::Win), true), "loss");
    assert_eq!(category(Some(C::CursedWin), true), "blessed loss");
    assert_eq!(category(Some(C::BlessedLoss), true), "cursed win");
    assert_eq!(category(Some(C::SyzygyWin), true), "syzygy loss");
    assert_eq!(category(Some(C::MaybeLoss), true), "maybe win");
    assert_eq!(category(Some(C::Draw), true), "draw");
    assert_eq!(category(Some(C::Unknown), true), "unknown");
    assert_eq!(category(None, false), "");
}

#[test]
fn filters_toggle_and_names_are_checked() {
    assert_eq!(toggled(&[1, 2], &2), vec![1]);
    assert_eq!(toggled(&[1], &2), vec![1, 2]);
    assert!(is_username("DrNykterstein"));
    assert!(!is_username("a"));
    assert!(!is_username("no spaces"));
}

struct Asked {
    board: RecordingBoard,
    followed: RefCell<Vec<Link>>,
}

impl Asked {
    fn install(cx: &mut gpui_kit::App) -> Rc<Asked> {
        Rc::new(Asked {
            board: RecordingBoard::install(cx),
            followed: RefCell::default(),
        })
    }

    fn opened(&self) -> Vec<String> {
        self.board
            .opened()
            .iter()
            .map(|opened| match opened {
                Opened::Pgn {
                    pgn,
                    unreadable: true,
                    ..
                } => pgn.clone(),
                other => panic!("an unreadable game says so: {other:?}"),
            })
            .collect()
    }

    fn origins(&self) -> Vec<Option<String>> {
        self.board
            .opened()
            .iter()
            .map(|opened| match opened {
                Opened::Pgn { lichess_id, .. } => lichess_id.clone(),
                other => panic!("not a game: {other:?}"),
            })
            .collect()
    }
}

struct Pages(Rc<Asked>);

impl Shell for Pages {
    fn open(&self, _: Page, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {}

    fn current(&self, _: &gpui_kit::App) -> Option<Page> {
        None
    }

    fn view(&self, _: Page, _: &gpui_kit::App) -> Option<gpui_kit::AnyView> {
        None
    }

    fn made(
        &self,
        _: Page,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::App,
    ) -> Option<gpui_kit::AnyView> {
        None
    }

    fn go(&self, _: Direction, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {}

    fn choose_section(&self, _: Section, _: Option<&'static str>, _: &mut gpui_kit::App) {}

    fn follow(&self, link: Link, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        self.0.followed.borrow_mut().push(link);
    }
}

fn listed(id: &str, winner: Option<Color>) -> ExplorerGame {
    ExplorerGame {
        id: id.into(),
        white: "White".into(),
        black: "Black".into(),
        winner,
        ..ExplorerGame::default()
    }
}

fn explorer_with_pages(app: &mut Started) -> (gpui_kit::Entity<PositionExplorer>, Rc<Asked>) {
    app.with_window(|window, cx| {
        let asked = Asked::install(cx);
        cx.set_global(Navigator(Rc::new(Pages(asked.clone()))));
        let explorer = cx.new(|cx| PositionExplorer::new(Layout::List, window, cx));
        (explorer, asked)
    })
}

#[gpui_kit::test]
fn only_the_game_opened_last_reaches_the_analysis_board(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script.on::<calls::ExportGame>(|call| Ok(format!("[Site \"{}\"] *", call.id.as_str())));
    let (explorer, asked) = explorer_with_pages(&mut app);
    let held = script.hold::<calls::ExportGame>();
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.open_game(listed("gameAAAA", None), window, cx);
            explorer.open_game(listed("gameBBBB", None), window, cx);
        })
    });
    app.cx().run_until_parked();
    held.release_one(1);
    app.cx().run_until_parked();
    held.release_one(0);
    app.cx().run_until_parked();
    assert_eq!(asked.opened(), ["[Site \"gameBBBB\"] *"]);
}

#[gpui_kit::test]
fn only_the_game_guessed_last_opens(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script.on::<calls::ExportGame>(|call| Ok(call.id.as_str().to_string()));
    let (explorer, asked) = explorer_with_pages(&mut app);
    let held = script.hold::<calls::ExportGame>();
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.guess_game(listed("gameAAAA", None), window, cx);
            explorer.guess_game(listed("gameBBBB", None), window, cx);
        })
    });
    app.cx().run_until_parked();
    held.release_one(1);
    app.cx().run_until_parked();
    held.release_one(0);
    app.cx().run_until_parked();
    assert_eq!(
        *asked.followed.borrow(),
        [Link::GuessMoves {
            pgn: "gameBBBB".into(),
            side: Some(Color::White),
        }]
    );
}

#[gpui_kit::test]
fn guessing_a_game_follows_a_link_as_the_winner(cx: &mut gpui_kit::TestAppContext) {
    let (mut app, script) = Started::scripted(cx);
    script.on::<calls::ExportGame>(|call| Ok(call.id.as_str().to_string()));
    let (explorer, asked) = explorer_with_pages(&mut app);
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.guess_game(listed("wonwon00", Some(Color::Black)), window, cx);
        })
    });
    app.cx().run_until_parked();
    app.with_window(|window, cx| {
        explorer.update(cx, |explorer, cx| {
            explorer.guess_game(listed("drawn000", None), window, cx);
        })
    });
    app.cx().run_until_parked();
    assert_eq!(
        *asked.followed.borrow(),
        [
            Link::GuessMoves {
                pgn: "wonwon00".into(),
                side: Some(Color::Black),
            },
            Link::GuessMoves {
                pgn: "drawn000".into(),
                side: Some(Color::White),
            },
        ]
    );
}

const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";

struct Host {
    explorer: Entity<PositionExplorer>,
    played: Vec<String>,
    focus: FocusHandle,
    _played: Subscription,
}

impl Host {
    fn new(layout: Layout, window: &mut Window, cx: &mut Context<Host>) -> Host {
        let explorer = cx.new(|cx| PositionExplorer::new(layout, window, cx));
        let played = cx.subscribe(&explorer, |host, _, event: &ExplorerEvent, _| {
            let ExplorerEvent::Play(uci) = event;
            host.played.push(uci.clone());
        });
        Host {
            explorer,
            played: Vec::new(),
            focus: cx.focus_handle(),
            _played: played,
        }
    }
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().size_full().child(self.explorer.clone())
    }
}

impl Focusable for Host {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PageView for Host {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Analysis;
    type Action = std::convert::Infallible;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Host::new(Layout::List, window, cx)
    }
}

fn info(id: &str, name: &str) -> DatabaseInfo {
    DatabaseInfo {
        id: id.into(),
        name: name.into(),
        source: DatabaseSource::Imported,
        games: 3,
        bytes: 3072,
        updated_at: 0,
        index_depth: 0,
        attribution: None,
        player: None,
        lichess_rating: None,
    }
}

fn counted(uci: &str, san: &str, [white, draws, black]: [i64; 3]) -> LookupMove {
    LookupMove {
        uci: uci.into(),
        san: san.into(),
        white: Some(white),
        draws: Some(draws),
        black: Some(black),
        category: None,
        dtz: None,
    }
}

fn game(id: &str, winner: Option<Color>) -> ExplorerGame {
    ExplorerGame {
        id: id.into(),
        white: "Carlsen".into(),
        black: "Nakamura".into(),
        white_rating: Some(2850.),
        black_rating: Some(2800.),
        winner,
        year: Some(2024),
        ..ExplorerGame::default()
    }
}

fn answer(call: &calls::PositionLookup) -> PositionLookup {
    let kind = call.kind;
    let tablebase = kind == PositionLookupKind::Tablebase;
    let moves = if tablebase {
        vec![LookupMove {
            category: Some(kchess_contracts::types::TablebaseCategory::Loss),
            dtz: Some(Some(-3)),
            ..counted("d7d5", "d5", [0, 0, 0])
        }]
    } else {
        vec![
            counted("c7c5", "c5", [40, 20, 40]),
            counted("e7e5", "e5", [30, 40, 30]),
        ]
    };
    let id = match kind {
        PositionLookupKind::Database => "7",
        PositionLookupKind::Masters => "masters1",
        _ => "lichess1",
    };
    PositionLookup {
        saved: SavedLookup {
            kind,
            fen: call.fen.as_str().to_string(),
            fetched_at: 0,
            total: Some(200),
            opening: None,
            category: tablebase.then_some(kchess_contracts::types::TablebaseCategory::Win),
            dtz: tablebase.then_some(Some(5)),
            games: (!tablebase).then(|| vec![game(id, Some(Color::Black))]),
            moves,
        },
        cached: false,
        stale: false,
        message: None,
    }
}

#[derive(Clone, Default)]
struct Core {
    lookups: Arc<Mutex<Vec<calls::PositionLookup>>>,
    databases: Arc<Mutex<Vec<DatabaseInfo>>>,
}

fn answering(
    core: &Core,
) -> impl FnMut(calls::PositionLookup) -> Result<PositionLookup, CoreError> + Send + 'static {
    let core = core.clone();
    move |call| {
        core.lookups.lock().unwrap().push(call.clone());
        Ok(answer(&call))
    }
}

struct Panel {
    driver: PageWindow<Host>,
    asked: Rc<Asked>,
    core: Core,
}

impl std::ops::Deref for Panel {
    type Target = PageWindow<Host>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Panel {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn panel(
    cx: &mut gpui_kit::TestAppContext,
    layout: Layout,
    prefs: Prefs,
    databases: Vec<DatabaseInfo>,
    accounts: &[&str],
) -> Panel {
    let (mut app, script) = Started::scripted(cx);
    let core = Core::default();
    *core.databases.lock().unwrap() = databases;
    let (asked_core, listed) = (core.clone(), core.clone());
    let settings = kchess_contracts::defaults::default_settings().core();
    let data = AppData {
        settings,
        accounts: accounts
            .iter()
            .map(|name| Account {
                username: (*name).into(),
                connected: true,
                last_synced_at: None,
                synced_play_time: None,
                game_alerts: true,
            })
            .collect(),
        game_count: 0,
    };
    script
        .on::<calls::PositionLookup>(answering(&asked_core))
        .on::<calls::GameDbStatus>(move |_| {
            Ok(GameDbStatus {
                databases: listed.databases.lock().unwrap().clone(),
                busy: false,
            })
        })
        .on::<calls::ExportGame>(|call| Ok(format!("lichess {}", call.id.as_str())))
        .on::<calls::MastersGame>(|call| Ok(format!("master {}", call.id.as_str())))
        .on::<calls::GameDbGame>(|call| {
            Ok(format!(
                "{} game {}",
                call.database.as_str(),
                call.game.get()
            ))
        })
        .answer::<calls::LoadData>(data)
        .answer::<calls::SetViewPreference>(());
    let asked = app.with_window(|_, cx| {
        let asked = Asked::install(cx);
        PositionExplorer::save_prefs(cx, prefs);
        script.changed_elsewhere(cx, vec![ProfileArea::GameDb]);
        asked
    });
    app.cx().run_until_parked();
    let size = gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1200.));
    let driver = PageWindow::open(app, script, size, move |window, cx| {
        Host::new(layout, window, cx)
    });
    let mut panel = Panel {
        driver,
        asked,
        core,
    };
    let moves = (layout == Layout::Grid).then(|| vec!["e2e4".to_string()]);
    panel.show_position(Variant::Standard, AFTER_E4, moves);
    panel
}

fn list(cx: &mut gpui_kit::TestAppContext) -> Panel {
    panel(cx, Layout::List, Prefs::default(), Vec::new(), &[])
}

impl Panel {
    fn show_position(&mut self, variant: Variant, fen: &str, moves: Option<Vec<String>>) {
        let fen = fen.to_string();
        self.on_page(move |host, _, cx| {
            host.explorer.update(cx, |explorer, cx| {
                explorer.show(variant, &fen, moves, true, cx)
            })
        });
    }

    fn explorer<R>(&mut self, read: impl FnOnce(&PositionExplorer, &App) -> R) -> R {
        self.read_with(|host, cx| read(host.explorer.read(cx), cx))
    }

    fn lookups(&self) -> Vec<calls::PositionLookup> {
        self.core.lookups.lock().unwrap().clone()
    }

    fn looked_up(&self) -> calls::PositionLookup {
        self.lookups().last().cloned().expect("a lookup")
    }

    fn options(&self) -> serde_json::Value {
        json!(self.looked_up().options)
    }

    fn look_up(&mut self) {
        self.click("explorer-lookup");
    }

    fn stored(&mut self) -> Prefs {
        self.read_with(|_, cx| PositionExplorer::prefs(cx))
    }

    fn shown_kind(&mut self) -> Option<PositionLookupKind> {
        self.explorer(|explorer, _| explorer.result_kind())
    }

    fn heading(&mut self) -> String {
        self.explorer(|explorer, cx| {
            let result = explorer.result.clone().expect("a result");
            explorer.heading(&result, cx)
        })
    }

    fn played(&mut self) -> Vec<String> {
        self.read(|host| host.played.clone())
    }

    fn typed(&mut self, field: impl Fn(&PositionExplorer) -> Entity<InputState>) -> String {
        self.explorer(|explorer, cx| field(explorer).read(cx).value().to_string())
    }

    fn list_databases(&mut self, databases: Vec<DatabaseInfo>) {
        *self.core.databases.lock().unwrap() = databases;
        let script = self.script.clone();
        self.in_window(move |_, cx| script.changed_elsewhere(cx, vec![ProfileArea::GameDb]));
    }

    fn choose_kind(&mut self, label: &str) {
        let index = self
            .kinds()
            .iter()
            .position(|kind| kind == label)
            .unwrap_or_else(|| panic!("a database named {label:?}"));
        self.click(("explorer-kind", index));
    }

    fn kinds(&mut self) -> Vec<String> {
        (0..KINDS_OFFERED)
            .filter_map(|index| self.label(("explorer-kind", index)))
            .collect()
    }
}

const KINDS_OFFERED: usize = super::KINDS.len();

fn size() -> gpui_kit::Size<gpui_kit::Pixels> {
    gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1200.))
}

fn kind_prefs(kind: PositionLookupKind) -> Prefs {
    Prefs {
        kind,
        ..Prefs::default()
    }
}

#[gpui_kit::test]
fn lichess_moves_are_listed_and_a_move_chosen_is_played(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    assert!(panel.lookups().is_empty(), "not until asked");
    assert!(!panel.shows(("explorer-move", 0usize)));
    panel.look_up();
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Opening);
    assert_eq!(asked.fen.as_str(), AFTER_E4);
    assert_eq!(
        panel.options(),
        json!({ "speeds": ["blitz", "rapid", "classical"], "ratings": [] })
    );
    assert_eq!(
        panel.label(("explorer-move", 0usize)).as_deref(),
        Some("Play c5")
    );
    assert_eq!(
        panel.label(("explorer-move", 1usize)).as_deref(),
        Some("Play e5")
    );
    assert_eq!(panel.heading(), "Lichess games");
    panel.click(("explorer-move", 1usize));
    assert_eq!(panel.played(), ["e7e5"]);

    assert!(!panel.shows(("explorer-guess", 0usize)));
    panel.click(("explorer-game", 0usize));
    assert_eq!(panel.asked.opened(), ["lichess lichess1"]);
    assert_eq!(panel.asked.origins(), [Some("lichess1".to_string())]);
}

#[gpui_kit::test]
fn another_position_clears_the_moves_until_looked_up(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.look_up();
    assert!(panel.shows(("explorer-move", 0usize)));
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    assert!(!panel.shows(("explorer-move", 0usize)));
    assert_eq!(panel.lookups().len(), 1);
    panel.look_up();
    assert_eq!(panel.looked_up().fen.as_str(), STANDARD_FEN);
}

#[gpui_kit::test]
fn masters_games_open_and_are_guessed_as_the_winner(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    assert!(panel.shows("explorer-filters"));
    assert_eq!(
        panel.kinds(),
        ["Lichess", "Masters", "Player", "Database", "Tablebase"]
    );
    panel.choose_kind("Masters");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Masters);
    assert_eq!(panel.options(), json!({}));
    assert_eq!(panel.stored().kind, PositionLookupKind::Masters);
    assert_eq!(panel.selected(("explorer-kind", 1usize)), Some(true));
    assert_eq!(panel.heading(), "Master games (over the board)");

    panel.click(("explorer-game", 0usize));
    assert_eq!(panel.asked.opened(), ["master masters1"]);
    assert_eq!(panel.asked.origins(), [None]);
    assert_eq!(panel.script.count::<calls::ExportGame>(), 0);

    panel.click(("explorer-guess", 0usize));
    let guess = Link::GuessMoves {
        pgn: "master masters1".into(),
        side: Some(Color::Black),
    };
    assert_eq!(panel.opened(), [format!("Practice:{guess:?}")]);
}

#[gpui_kit::test]
fn a_since_filter_kept_for_masters_games_can_be_cleared_there(cx: &mut gpui_kit::TestAppContext) {
    let prefs = Prefs {
        kind: PositionLookupKind::Masters,
        since: "2020-01".into(),
        ..Prefs::default()
    };
    let mut panel = panel(cx, Layout::List, prefs, Vec::new(), &[]);
    panel.look_up();
    assert_eq!(panel.options(), json!({ "since": "2020" }));
    panel.click("explorer-filters");
    panel.click_label("Since");
    panel.press("secondary-a");
    panel.press("backspace");
    panel.look_up();
    assert_eq!(panel.options(), json!({}));
}

#[gpui_kit::test]
fn a_players_games_are_looked_up_once_named(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Player");
    assert!(panel.lookups().is_empty(), "no name to look up");
    assert_eq!(panel.disabled("explorer-lookup"), Some(true));

    panel.type_text("DrNykterstein");
    assert_eq!(panel.stored().player, "DrNykterstein");
    assert!(panel.lookups().is_empty(), "not while typing");
    panel.press("enter");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Player);
    assert_eq!(
        panel.options(),
        json!({ "player": "DrNykterstein", "color": "white",
                "speeds": ["blitz", "rapid", "classical"] })
    );
    assert_eq!(panel.heading(), "Games of DrNykterstein as white");

    panel.click_label("as Black");
    assert_eq!(panel.stored().color, Color::Black);
    panel.look_up();
    assert_eq!(panel.options()["color"], "black");
    assert_eq!(panel.heading(), "Games of DrNykterstein as black");
}

#[gpui_kit::test]
fn the_heading_names_the_player_looked_up_not_the_one_typed(cx: &mut gpui_kit::TestAppContext) {
    let prefs = Prefs {
        kind: PositionLookupKind::Player,
        player: "DrNykterstein".into(),
        ..Prefs::default()
    };
    let mut panel = panel(cx, Layout::List, prefs, Vec::new(), &[]);
    panel.look_up();
    assert_eq!(panel.heading(), "Games of DrNykterstein as white");
    panel.click_label("as Black");

    panel.on_page(|host, window, cx| {
        let field = host.explorer.read(cx).player.clone();
        field.update(cx, |field, cx| field.focus(window, cx));
    });
    panel.press("secondary-a");
    panel.type_text("Hikaru");
    assert_eq!(panel.heading(), "Games of DrNykterstein as white");
    panel.look_up();
    assert_eq!(panel.heading(), "Games of Hikaru as black");
}

#[gpui_kit::test]
fn the_connected_accounts_are_offered_as_players(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::List,
        kind_prefs(PositionLookupKind::Player),
        Vec::new(),
        &["alice", "bob"],
    );
    assert_eq!(panel.stored().player, "alice");
    assert_eq!(panel.typed(|explorer| explorer.player.clone()), "alice");
    assert_eq!(
        panel.label(("explorer-account", 0usize)).as_deref(),
        Some("bob")
    );
    assert!(
        !panel.shows(("explorer-account", 1usize)),
        "alice is chosen"
    );
    panel.click(("explorer-account", 0usize));
    assert_eq!(panel.stored().player, "bob");
    assert_eq!(panel.typed(|explorer| explorer.player.clone()), "bob");
    panel.look_up();
    assert_eq!(panel.options()["player"], "bob");
}

#[gpui_kit::test]
fn lichess_filters_are_kept_and_sent_with_the_next_lookup(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    assert!(!panel.shows_label("Blitz"));
    panel.click("explorer-filters");
    panel.click_label("Blitz");
    panel.click_label("Bullet");
    panel.click_label("2000");
    panel.click_label("Since");
    panel.type_text("2020-01");
    assert!(panel.lookups().is_empty(), "the list waits to be asked");
    let stored = panel.stored();
    assert_eq!(
        stored.speeds,
        [Speed::Rapid, Speed::Classical, Speed::Bullet]
    );
    assert_eq!(stored.ratings, [2000.]);
    assert_eq!(stored.since, "2020-01");
    panel.look_up();
    assert_eq!(
        panel.options(),
        json!({ "speeds": ["rapid", "classical", "bullet"], "ratings": [2000],
                "since": "2020-01" })
    );
    panel.click_label("2000");
    assert!(panel.stored().ratings.is_empty(), "toggled off again");
    panel.click("explorer-filters");
    assert!(!panel.shows_label("Blitz"), "the filters closed");
}

#[gpui_kit::test]
fn following_moves_looks_up_each_position_shown_once(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.click("explorer-follow-label");
    assert!(panel.stored().follow);
    assert_eq!(panel.lookups().len(), 1, "looked up at once");
    panel.wait(FOLLOW_DELAY);
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    assert_eq!(panel.lookups().len(), 2, "the board had settled");
    assert_eq!(panel.looked_up().fen.as_str(), STANDARD_FEN);
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 2, "shown already");

    panel.show_position(Variant::Standard, AFTER_E4, None);
    assert_eq!(panel.lookups().len(), 3);
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    assert_eq!(
        panel.shown_kind(),
        None,
        "the last position's moves are gone"
    );
    assert_eq!(panel.lookups().len(), 3, "not until the board settles");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 4);
    assert_eq!(panel.looked_up().fen.as_str(), STANDARD_FEN);

    panel.click("explorer-follow-label");
    assert!(!panel.stored().follow);
    panel.show_position(Variant::Standard, AFTER_E4, None);
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 4, "no longer following");
}

fn grid(cx: &mut gpui_kit::TestAppContext) -> Panel {
    panel(cx, Layout::Grid, Prefs::default(), Vec::new(), &[])
}

impl Panel {
    fn play(&mut self, moves: &[&str]) -> String {
        let moves: Vec<String> = moves.iter().map(ToString::to_string).collect();
        let fen = kchess_domain::replay::replay_positions(STANDARD_FEN, &moves)
            .last()
            .expect("a position")
            .fen
            .clone();
        self.show_position(Variant::Standard, &fen, Some(moves));
        fen
    }
}

#[gpui_kit::test]
fn a_quick_burst_of_moves_asks_for_its_first_and_last_positions(cx: &mut gpui_kit::TestAppContext) {
    let step = FOLLOW_DELAY / 2;
    let mut panel = grid(cx);
    panel.wait(FOLLOW_DELAY);
    let before = panel.lookups().len();
    let first = panel.play(&["d2d4"]);
    assert_eq!(panel.lookups().len(), before + 1, "asked at once");
    assert_eq!(panel.looked_up().fen.as_str(), first);
    let mut last = first;
    for moves in [
        &["d2d4", "d7d5"][..],
        &["d2d4", "d7d5", "c2c4"],
        &["d2d4", "d7d5", "c2c4", "e7e6"],
    ] {
        panel.wait(step);
        last = panel.play(moves);
        assert_eq!(panel.lookups().len(), before + 1, "still moving");
    }
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 2);
    assert_eq!(panel.looked_up().fen.as_str(), last);

    let next = panel.play(&["d2d4"]);
    assert_eq!(
        panel.lookups().len(),
        before + 3,
        "the quiet time counts from the last move, not from its lookup"
    );
    assert_eq!(panel.looked_up().fen.as_str(), next);
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 3);
}

#[gpui_kit::test]
fn a_filter_changed_beside_a_move_is_asked_with_it_once(cx: &mut gpui_kit::TestAppContext) {
    let step = FOLLOW_DELAY / 2;
    let mut panel = grid(cx);
    panel.click("explorer-filters");
    panel.wait(FOLLOW_DELAY);
    let before = panel.lookups().len();

    panel.click_label("Since");
    panel.type_text("2021-03");
    assert_eq!(panel.lookups().len(), before, "not while typing");
    panel.play(&["d2d4"]);
    assert_eq!(panel.lookups().len(), before + 1, "the move asks at once");
    assert_eq!(panel.options()["since"], "2021-03");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 1, "the filter came with it");

    panel.play(&["c2c4"]);
    panel.wait(step);
    panel.click_label("2000");
    assert_eq!(panel.lookups().len(), before + 2, "the filter waits");
    panel.wait(step);
    let settled = panel.play(&["g1f3"]);
    assert_eq!(
        panel.lookups().len(),
        before + 3,
        "a filter does not hold up the next move"
    );
    assert_eq!(panel.looked_up().fen.as_str(), settled);
    let with_rating = panel.options();
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 3);

    panel.play(&["b1c3"]);
    panel.click_label("2000");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 5, "asked again without it");
    assert_ne!(panel.options()["ratings"], with_rating["ratings"]);
}

#[gpui_kit::test]
fn a_move_on_the_player_tab_waits_until_the_board_settles(cx: &mut gpui_kit::TestAppContext) {
    let prefs = Prefs {
        player: "alice".into(),
        ..kind_prefs(PositionLookupKind::Player)
    };
    let mut panel = panel(cx, Layout::Grid, prefs, Vec::new(), &["alice"]);
    panel.wait(FOLLOW_DELAY);
    let before = panel.lookups().len();
    panel.play(&["d2d4"]);
    assert_eq!(panel.lookups().len(), before, "waits even so");
    panel.wait(FOLLOW_DELAY / 2);
    let last = panel.play(&["d2d4", "d7d5"]);
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 1, "one stream, never left");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Player);
    assert_eq!(panel.looked_up().fen.as_str(), last);

    panel.choose_kind("Lichess");
    panel.wait(FOLLOW_DELAY);
    let before = panel.lookups().len();
    panel.play(&["c2c4"]);
    assert_eq!(panel.lookups().len(), before + 1, "Lichess asks at once");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Opening);
}

#[gpui_kit::test]
fn a_lookup_on_its_way_loads_and_the_latest_one_is_shown(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    let held = panel.script.hold::<calls::PositionLookup>();
    panel.look_up();
    assert!(panel.explorer(|explorer, _| explorer.busy));
    panel.choose_kind("Masters");
    assert_eq!(held.held(), 2);
    held.release_one(1);
    panel.settle();
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Masters));
    assert!(!panel.explorer(|explorer, _| explorer.busy));
    held.release_one(0);
    panel.settle();
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Masters));
}

#[gpui_kit::test]
fn a_failed_lookup_says_why_until_one_answers(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel
        .script
        .fail::<calls::PositionLookup>("Lichess is not answering.");
    panel.look_up();
    let failure = |panel: &mut Panel| {
        panel.explorer(|explorer, _| {
            explorer
                .failure
                .as_ref()
                .map(|cause| kchess_ui::text::said(&cause.said))
        })
    };
    assert_eq!(
        failure(&mut panel).as_deref(),
        Some("Lichess is not answering.")
    );
    assert_eq!(panel.shown_kind(), None);
    assert!(!panel.explorer(|explorer, _| explorer.busy));
    assert!(
        !panel.shows("explorer-retry"),
        "the list has its own Look up"
    );
    assert!(!panel.shows("explorer-connect"));

    panel.script.on::<calls::PositionLookup>(|_| {
        Err(CoreError::new(kchess_contracts::said::Said::data("")))
    });
    panel.look_up();
    assert_eq!(failure(&mut panel).as_deref(), Some("Lookup failed."));

    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(answering(&core));
    panel.look_up();
    assert_eq!(failure(&mut panel), None);
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Opening));
}

#[gpui_kit::test]
fn a_lookup_needing_an_account_is_made_again_once_one_connects(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.script.on::<calls::PositionLookup>(|_| {
        Err(CoreError::new(kchess_contracts::said::Said::data(
            "Connect a Lichess account.",
        ))
        .with_kind(ErrorKind::Login))
    });
    panel.look_up();
    assert!(panel.shows("explorer-connect"));
    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(answering(&core));
    panel.in_window(|_, cx| {
        let settings = kchess_contracts::defaults::default_settings().core();
        crate::accounts::handle(cx).update(cx, |accounts, cx| {
            accounts.data = Some(AppData {
                settings,
                accounts: vec![Account {
                    username: "alice".into(),
                    connected: true,
                    last_synced_at: None,
                    synced_play_time: None,
                    game_alerts: true,
                }],
                game_count: 0,
            });
            cx.notify();
        });
    });
    assert_eq!(panel.lookups().len(), 1, "looked up again");
    assert_eq!(panel.shown_kind(), Some(PositionLookupKind::Opening));
    assert!(!panel.shows("explorer-connect"));
}

#[gpui_kit::test]
fn the_database_tab_offers_an_import_until_one_arrives(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Database");
    assert!(panel.lookups().is_empty());
    assert!(panel.shows("gamedb-import"));
    assert_eq!(panel.disabled("explorer-lookup"), Some(true));

    panel.list_databases(vec![info("tata", "Tata Steel")]);
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Database);
    assert_eq!(panel.options(), json!({ "database": "tata" }));
    assert_eq!(panel.stored().database, "tata");
    assert!(!panel.shows("gamedb-import"));
    assert!(
        !panel.shows_label("Game database"),
        "one database: no choice"
    );
    assert_eq!(panel.heading(), "Tata Steel");

    panel.click(("explorer-game", 0usize));
    assert_eq!(panel.asked.opened(), ["tata game 7"]);
    assert_eq!(panel.asked.origins(), [None]);
    panel.click(("explorer-guess", 0usize));
    assert_eq!(panel.opened().len(), 1, "guessed through");
}

#[gpui_kit::test]
fn a_game_databases_filters_look_it_up_again(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::List,
        kind_prefs(PositionLookupKind::Database),
        vec![info("tata", "Tata Steel"), info("wijk", "Wijk 2023")],
        &[],
    );
    panel.look_up();
    assert_eq!(panel.options(), json!({ "database": "tata" }));

    panel.click_label("Game database");
    panel.press("down");
    panel.press("enter");
    assert_eq!(panel.options(), json!({ "database": "wijk" }));
    assert_eq!(panel.stored().database, "wijk");
    assert_eq!(panel.heading(), "Wijk 2023");

    let before = panel.lookups().len();
    assert!(
        !panel.shows_label("either side"),
        "no player to take a side"
    );
    panel.click_label("Player name");
    panel.type_text("Carlsen");
    assert_eq!(panel.lookups().len(), before, "not while typing");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(
        panel.options(),
        json!({ "database": "wijk", "player": "Carlsen" })
    );
    assert_eq!(panel.heading(), "Wijk 2023 · Carlsen");

    panel.click_label("as Black");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.options()["color"], "black");
    panel.click("explorer-filters");
    panel.click_label("2400+");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.options()["minElo"], 2400);
    let stored = panel.stored();
    assert_eq!(
        (stored.db_player.as_str(), stored.db_color, stored.min_elo),
        ("Carlsen", Some(Color::Black), 2400)
    );
}

#[gpui_kit::test]
fn a_database_deleted_elsewhere_is_replaced_by_the_first_left(cx: &mut gpui_kit::TestAppContext) {
    let prefs = Prefs {
        kind: PositionLookupKind::Database,
        database: "wijk".into(),
        ..Prefs::default()
    };
    let mut panel = panel(
        cx,
        Layout::List,
        prefs,
        vec![info("tata", "Tata Steel"), info("wijk", "Wijk 2023")],
        &[],
    );
    panel.look_up();
    assert_eq!(panel.options(), json!({ "database": "wijk" }));
    let before = panel.lookups().len();
    panel.list_databases(vec![info("tata", "Tata Steel")]);
    assert_eq!(panel.stored().database, "tata");
    assert_eq!(panel.lookups().len(), before + 1);
    assert_eq!(panel.options(), json!({ "database": "tata" }));
    assert_eq!(panel.heading(), "Tata Steel");
}

#[gpui_kit::test]
fn a_game_that_cannot_be_read_opens_nothing(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.look_up();
    panel
        .script
        .fail::<calls::ExportGame>("Lichess is not answering.");
    panel.click(("explorer-game", 0usize));
    panel
        .script
        .fail::<calls::ExportGame>("Lichess is not answering.");
    panel.click(("explorer-game", 0usize));
    assert!(panel.asked.opened().is_empty());
    assert_eq!(panel.script.count::<calls::ExportGame>(), 2);

    panel.list_databases(vec![info("tata", "Tata Steel")]);
    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(move |call| {
        core.lookups.lock().unwrap().push(call.clone());
        let mut found = answer(&call);
        found.saved.games = Some(vec![game("not-a-number", None)]);
        Ok(found)
    });
    panel.choose_kind("Database");
    panel.click(("explorer-game", 0usize));
    panel.click(("explorer-guess", 0usize));
    assert!(panel.asked.opened().is_empty());
    assert!(panel.opened().is_empty());
    assert_eq!(panel.script.count::<calls::GameDbGame>(), 0);
}

#[gpui_kit::test]
fn the_tablebase_says_who_wins_with_each_move(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Tablebase");
    assert_eq!(panel.looked_up().kind, PositionLookupKind::Tablebase);
    assert_eq!(panel.options(), json!({}));
    assert!(!panel.shows("explorer-filters"));
    assert_eq!(panel.heading(), "Tablebase · win for the side to move");
    assert_eq!(
        panel.label(("explorer-move", 0usize)).as_deref(),
        Some("Play d5")
    );
    assert!(!panel.shows(("explorer-game", 0usize)), "no games");
    panel.click(("explorer-move", 0usize));
    assert_eq!(panel.played(), ["d7d5"]);
}

#[gpui_kit::test]
fn a_variants_position_is_looked_up_where_its_games_are(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::List,
        kind_prefs(PositionLookupKind::Masters),
        Vec::new(),
        &[],
    );
    panel.show_position(Variant::Atomic, AFTER_E4, None);
    assert_eq!(panel.kinds(), ["Lichess", "Player", "Tablebase"]);
    assert_eq!(panel.selected(("explorer-kind", 0usize)), Some(true));
    panel.look_up();
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Opening);
    assert_eq!(
        asked.options.and_then(|options| options.variant),
        Some(Variant::Atomic)
    );
    assert_eq!(panel.stored().kind, PositionLookupKind::Masters, "kept");

    panel.show_position(Variant::Standard, AFTER_E4, None);
    assert_eq!(panel.kinds().len(), 5);
    assert_eq!(panel.selected(("explorer-kind", 1usize)), Some(true));
    panel.look_up();
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Masters);
    assert_eq!(asked.options.and_then(|options| options.variant), None);
}

#[gpui_kit::test]
fn the_settings_are_kept_for_the_next_time(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = list(cx);
    panel.choose_kind("Player");
    panel.type_text("DrNykterstein");
    panel.click_label("as Black");
    panel.click("explorer-follow-label");

    panel.reopen(Some(size()), |window, cx| {
        Host::new(Layout::List, window, cx)
    });
    assert_eq!(
        panel.typed(|explorer| explorer.player.clone()),
        "DrNykterstein"
    );
    let before = panel.lookups().len();
    panel.show_position(Variant::Standard, STANDARD_FEN, None);
    assert_eq!(panel.selected(("explorer-kind", 2usize)), Some(true));
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), before + 1, "following moves");
    let asked = panel.looked_up();
    assert_eq!(asked.kind, PositionLookupKind::Player);
    assert_eq!(asked.fen.as_str(), STANDARD_FEN);
    assert_eq!(panel.options()["player"], "DrNykterstein");
    assert_eq!(panel.options()["color"], "black");
}

#[gpui_kit::test]
fn the_grid_follows_its_line_and_names_each_continuation(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = panel(
        cx,
        Layout::Grid,
        kind_prefs(PositionLookupKind::Tablebase),
        Vec::new(),
        &[],
    );
    assert_eq!(
        panel.stored().kind,
        PositionLookupKind::Opening,
        "no tablebase"
    );
    assert_eq!(panel.kinds(), ["Lichess", "Masters", "Player", "Database"]);
    assert!(!panel.shows("explorer-lookup"), "the grid follows");
    assert_eq!(panel.lookups().len(), 1, "looked up at once");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 1, "and only once");
    let sicilian = panel.label(("explorer-tile", 0usize)).unwrap();
    assert!(
        sicilian.starts_with("c5, ") && sicilian.contains("Sicilian"),
        "{sicilian}"
    );
    panel.click(("explorer-tile", 1usize));
    assert_eq!(panel.played(), ["e7e5"]);

    panel.click("explorer-filters");
    panel.click_label("Since");
    panel.type_text("2021-03");
    assert_eq!(panel.lookups().len(), 1, "not while typing");
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.lookups().len(), 2);
    assert_eq!(panel.options()["since"], "2021-03");
}

#[gpui_kit::test]
fn a_failure_in_the_grid_offers_try_again(cx: &mut gpui_kit::TestAppContext) {
    let mut panel = grid(cx);
    panel.wait(FOLLOW_DELAY);
    panel
        .script
        .fail::<calls::PositionLookup>("Lichess is not answering.");
    panel.play(&["d2d4"]);
    assert!(panel.shows("explorer-retry"));
    let core = panel.core.clone();
    panel.script.on::<calls::PositionLookup>(answering(&core));
    panel.click("explorer-retry");
    assert!(!panel.shows("explorer-retry"));
    assert!(panel.shows(("explorer-tile", 0usize)));
}

#[gpui_kit::test]
fn another_account_chosen_in_the_grid_is_looked_up(cx: &mut gpui_kit::TestAppContext) {
    let prefs = Prefs {
        kind: PositionLookupKind::Player,
        player: "alice".into(),
        ..Prefs::default()
    };
    let mut panel = panel(cx, Layout::Grid, prefs, Vec::new(), &["alice", "bobby"]);
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.options()["player"], "alice");
    panel.click(("explorer-account", 0usize));
    panel.wait(FOLLOW_DELAY);
    assert_eq!(panel.options()["player"], "bobby");
    assert_eq!(panel.heading(), "Games of bobby as white");
}
